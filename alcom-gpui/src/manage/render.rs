/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! The manage screen's render: the header bar (`ProjectViewHeader`), the
//! page body (resolve card, migration cards, the package list card) and
//! the three dialogs, plus the anchored menus the triggers open.
//!
//! Layout follows the old UI's `-package-list-card.tsx` / `index.tsx`
//! class names; colours and spacing come from the theme tokens only. The
//! bulk card renders inside a zero-height overflow-hidden wrapper while
//! the selection is empty, mirroring the old grid's `0fr` collapse: the
//! strings stay in the layout inventory (the old extraction records
//! clipped nodes too) while nothing paints.
//!
//! The operation builders here are the old UI's `packageChange.mutate`
//! call sites: each button maps its row/selection state to a
//! [`RequestedOperation`] (the old mutation's argument) and hands it to
//! [`ManageScreen::request_operation`].

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    App, Bounds, ClickEvent, Context, Div, ElementId, FontWeight, InteractiveElement, IntoElement,
    ParentElement, Pixels, SharedString, Stateful, StatefulInteractiveElement, Styled, StyledText,
    Window, div, px, svg,
};

use alcom_core::dto::TauriPackage;
use alcom_core::operations::project::TauriConflictInfo;
use alcom_core::operations::projects::TauriProject;

use crate::i18n::{Language, LocaleSet, Values};
use crate::manage::changes::{
    BulkUpdateMode, ChangeKind, PackageChangeDisplay, RequestedOperation,
};
use crate::manage::migration::{
    ChangeUnityKind, ConfirmDialogKind, MigrationRequest, ProjectBackupType,
    confirm_dialog_backup_choices, confirm_dialog_button, migration_header_key,
    migration_requests_for,
};
use crate::manage::migration_flow::MigrationPhase;
use crate::manage::rows::{PackageLatestInfo, PackageRowInfo, to_version_string};
use crate::manage::view::{LatestKey, ManageScreen, MigrationCard, OpPhase};
use crate::projects::dialogs::{name_from_path, rich};
use crate::projects::icons::{Icon, svg_bytes};
use crate::projects::row_actions::open_unity_button;
use crate::projects::search_field::{FocusedFieldElement, search_field};
use crate::projects::unity::UnityStatusInfo;
use crate::projects_view::ProjectsView;
use crate::theme::Theme;
use crate::view_actions::{on_manage_click, on_view_action, on_view_click, on_view_open_change};
use crate::widgets::button::{Button, ButtonIcon, ButtonSize, ButtonVariant, split_pair};
use crate::widgets::context_menu::ContextMenu;
use crate::widgets::dialog::Dialog;
use crate::widgets::dropdown::MenuItem;
use crate::widgets::form::{Card, Checkbox, Separator};
use crate::widgets::progress::Progress;

// ---------------------------------------------------------------------------
// Header
// ---------------------------------------------------------------------------

/// The header bar (`ProjectViewHeader`): the back button, the project name
/// and location, the Unity version selector and the open-unity button with
/// its chevron menu.
#[allow(clippy::too_many_arguments)]
pub fn header(
    manage: &mut ManageScreen,
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    project: Option<&TauriProject>,
    status: Option<&UnityStatusInfo>,
    loading: bool,
    cx: &mut Context<ProjectsView>,
) -> Div {
    let colors = &theme.colors;
    let spacing = &theme.spacing;
    let weak = cx.entity().downgrade();

    // The back button: the ghost `ArrowLeft` icon button returns to the
    // projects list.
    let back = Button::icon_only("alcom-manage-back")
        .variant(ButtonVariant::Ghost)
        .size(ButtonSize::Icon)
        .icon(ButtonIcon::new(
            svg_bytes(Icon::ArrowLeft, colors.accent_foreground),
            px(20.0),
            colors.accent_foreground,
        ))
        // The back button is the one manage click whose action mutates the
        // ROOT entity (`view.manage = None`), so it runs on the view-level
        // click core instead of the screen-level wrapper.
        .on_click(on_view_click(&weak, |view, _, cx| {
            view.manage = None;
            cx.notify();
        }))
        .navbar()
        .build(theme);

    // The name column: the display name (or the directory name) over the
    // location line with the path as a `<path>` chip.
    let project_name = manage
        .load
        .data()
        .and_then(|data| data.details.display_name.clone())
        .unwrap_or_else(|| name_from_path(&manage.project_path));
    let location: StyledText = rich(
        theme,
        locales,
        language,
        "projects:manage:project location",
        &Values::new().var("path", manage.project_path.clone()),
    );
    let names = div()
        .flex()
        .flex_col()
        .child(
            div()
                .font_weight(FontWeight::BOLD)
                .text_size(theme.typography.base)
                .line_height(theme.typography.line_base())
                .child(project_name),
        )
        .child(
            div()
                .text_size(theme.typography.sm)
                .line_height(theme.typography.line_sm())
                .child(location),
        );

    // The Unity version selector: a bordered trigger showing the current
    // version (or the literal `Loading...` while details load — the old
    // trigger renders the untranslated string); the menu lives in `menus`.
    //
    // Height stays `h_9` even under compact (#035 audit): the old trigger's
    // `compact:h-8` (select.tsx:38) never wins — `HNavBarElementSlot`
    // (layout.tsx:82-85) injects `compact:h-9` into its className
    // (manage/index.tsx:642-649 → :329) and `cn` keeps the later class, so
    // the slotted navbar trigger keeps 36px (the unslotted row-level
    // trigger does shrink; the navbar buttons opt out the same way,
    // button.tsx:32 + `HNavBarButton`).
    //
    // Chrome: `border-input` + `bg-transparent` / `dark:bg-input/30` /
    // `dark:hover:bg-input/50` (select.tsx:38). The input border token is
    // palette-equal to `border` in both modes (no pixel delta); the fill is
    // the shared field background (light: the card fill, dark: `input/30`),
    // which the kit Select and the unslotted row trigger below both use.
    // The dark hover follows the kit Select's — the old class is dark-only
    // and the row trigger carries the fill but not the hover.
    let unity_loaded = manage.load.data().is_some();
    let unity_trigger_label: SharedString = match manage.load.data() {
        Some(data) => data.details.unity_str.clone().into(),
        None => "Loading...".into(),
    };
    // Finding F4: probe-window anchor (the old radix `Select` trigger).
    let unity_probe = MenuProbe::new("manage-unity-trigger");
    let mut unity_trigger = div()
        .id("alcom-manage-unity-trigger")
        .h(spacing.h_9)
        // The old radix SelectTrigger carries `min-w-[12.5rem]`: the
        // trigger is 200px wide even when its label is shorter.
        .min_w(spacing.select_trigger_min_w)
        .px(spacing.sp_3)
        .rounded(theme.radii.md)
        .border(spacing.h_px)
        .border_color(colors.input)
        .bg(crate::widgets::field_background(theme))
        .flex()
        .flex_row()
        .items_center()
        .gap(spacing.sp_2)
        .cursor_pointer()
        .text_color(if unity_loaded {
            colors.foreground
        } else {
            colors.primary
        })
        .on_click(unity_probe.click(&weak, |manage, bounds, cx| {
            manage.unity_menu_below = bounds;
            cx.notify();
        }))
        .child(div().child(unity_trigger_label))
        .child(icon(Icon::ChevronDown, colors.accent_foreground, px(16.0)));

    // The old `dark:hover:bg-input/50` (select.tsx:38) — the kit Select's
    // dark hover (widgets/form.rs).
    if theme.is_dark {
        unity_trigger = unity_trigger.hover(|style| {
            style.bg(theme
                .colors
                .input
                .opacity(theme.effects.input_dark_hover_alpha))
        });
    }

    let unity_label = div().py(px(6.0)).font_weight(FontWeight::BOLD).child(
        locales
            .t(language, "projects:manage:unity version", &Values::new())
            .into_owned(),
    );

    // The open-unity button and its chevron menu (the old `ProjectButton`
    // inside the `flex divide-x` group, manage/index.tsx:847-864).
    let unity_group: Div = match project {
        Some(project) => {
            // Finding F4: probe-window anchor (the old `DropdownMenu` trigger).
            let project_probe = MenuProbe::new("manage-project-chevron");
            let chevron = Button::icon_only("alcom-manage-project-chevron")
                .variant(ButtonVariant::Default)
                .size(ButtonSize::Icon)
                .icon(ButtonIcon::new(
                    svg_bytes(Icon::ChevronDown, colors.accent_foreground),
                    px(16.0),
                    colors.accent_foreground,
                ))
                .on_click(project_probe.click(&weak, |manage, bounds, cx| {
                    manage.project_menu_below = bounds;
                    // The old menu's content remounts on open,
                    // refetching `projectGetUnityPath` — the
                    // forget entry's visibility (ticket #030).
                    manage.refresh_project_unity_path(cx);
                    cx.notify();
                }))
                .rounded_left_none()
                .navbar()
                .build(theme)
                // The old trigger is a default Button wrapping only the
                // chevron: 40x36 at parity (manage/index.tsx:864).
                .w(px(40.0));
            split_pair(
                theme,
                open_unity_button(
                    theme, locales, language, project, status, false, loading, false, true, true,
                    None, cx,
                ),
                project_probe.wrap(chevron),
            )
        }
        None => div(),
    };

    let trailing = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(spacing.sp_2)
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(spacing.sp_1)
                .child(unity_label)
                .child(unity_probe.wrap(unity_trigger)),
        )
        .child(unity_group);

    let inner = div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(spacing.sp_2)
        .w_full()
        // The old `HNavBarText` block is `h-9`: the content row stays 36px
        // and the two-line name block overflows it (layout.tsx:79).
        .h(spacing.h_9)
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(spacing.sp_2)
                .child(back)
                .child(names),
        )
        .child(trailing);

    // The old `HNavBar` Card (`rounded-xl border bg-card shadow-xs`):
    // `px-2 py-2 compact:p-1` (components/layout.tsx:48-50).
    let card = div()
        .rounded(theme.radii.lg)
        .border(spacing.h_px)
        .border_color(colors.border)
        .bg(colors.card);
    let card = if theme.compact {
        card.p(spacing.sp_1)
    } else {
        card.px(spacing.sp_2).py(spacing.sp_2)
    };
    card.child(inner)
}

// ---------------------------------------------------------------------------
// Body
// ---------------------------------------------------------------------------

/// The page body: the resolve card, the migration cards and the package
/// list card (heading, progress bar, bulk card, table).
pub fn body(
    manage: &mut ManageScreen,
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    loading: bool,
    cx: &mut Context<ProjectsView>,
) -> Div {
    // The old `VStack` default: `gap-3 compact:gap-2`
    // (components/layout.tsx:26).
    let mut column = div()
        .flex()
        .flex_col()
        .w_full()
        .h_full()
        .gap(if theme.compact {
            theme.spacing.sp_2
        } else {
            theme.spacing.sp_3
        });

    // The resolve card (`SuggestResolveProjectCard`).
    if manage
        .load
        .data()
        .map(|data| data.details.should_resolve)
        .unwrap_or(false)
    {
        column = column.child(resolve_card(theme, locales, language, loading, cx));
    }

    // The migration cards (`MigrationCards`); the migrate button starts the
    // Unity-version migration flow (ticket #015). Each request carries the
    // card's target version and China-variant allowance.
    if let Some(data) = manage.load.data() {
        let requests = migration_requests_for(&data.details, &data.unity_versions);
        for request in &requests {
            column = column.child(migration_card(request, theme, locales, language, cx));
        }
    }

    column = column.child(list_card(manage, theme, locales, language, loading, cx));
    column
}

/// The card row layout shared by the resolve and migration cards: the
/// text block left, the ghost-destructive button right.
fn card_row(theme: &Theme, text_lines: Vec<SharedString>, button: Stateful<Div>) -> Div {
    let spacing = &theme.spacing;
    // The old resolve/migration cards: `p-2 compact:p-1`
    // (manage/index.tsx:348/:495/:531/:555).
    Card::new()
        .padding(if theme.compact {
            spacing.sp_1
        } else {
            spacing.sp_2
        })
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(spacing.sp_2)
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .py(px(6.0))
                        .pl(spacing.sp_2)
                        .text_size(theme.typography.sm)
                        .line_height(theme.typography.line_sm())
                        .font_weight(FontWeight::BOLD)
                        .children(text_lines.into_iter().map(|line| div().child(line))),
                )
                .child(div().flex_1())
                .child(button),
        )
        .build(theme)
}

/// The `SuggestResolveProjectCard`: the suggestion text plus the resolve
/// request button.
fn resolve_card(
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    loading: bool,
    cx: &mut Context<ProjectsView>,
) -> Div {
    let weak = cx.entity().downgrade();
    // The old UI renders this with `tc()`: every locale but ja and ko embed
    // a `<br>`, which the plain path would print literally. The rich plain
    // text carries the break as `\n`; each line becomes a card text line,
    // the same shape the migration card below uses.
    let text = locales
        .translate_rich(language, "projects:manage:suggest resolve", &Values::new())
        .to_plain_text();
    let button = Button::new(
        "alcom-manage-resolve",
        locales.t(language, "projects:manage:button:resolve", &Values::new()),
    )
    .variant(ButtonVariant::GhostDestructive)
    .disabled(loading)
    .on_click(on_manage_click(&weak, |manage, cx| {
        manage.request_operation(RequestedOperation::Resolve, cx);
    }))
    .build(theme);
    let text_lines: Vec<SharedString> = text
        .split('\n')
        .map(|line| line.to_string().into())
        .collect();
    card_row(theme, text_lines, button)
}

/// One migration card: the text block plus the migrate button that starts
/// the Unity-version migration flow (ticket #015).
fn migration_card(
    request: &MigrationRequest,
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    cx: &mut Context<ProjectsView>,
) -> Div {
    let weak = cx.entity().downgrade();
    let target_version = request.target_version.clone();
    let may_use_china_variant = request.may_use_china_variant;
    let mut text_lines: Vec<SharedString> = Vec::new();
    match &request.card {
        MigrationCard::Major { current, target } => {
            // The hardcoded beta note ahead of the localized sentence
            // (the old card renders them as one `<p>` with a `<br>`).
            text_lines.push(
                "Note! You're using a beta version of ALCOM. This migration warning \
                 might be shown for versions that are in beta in VRChat at that time."
                    .into(),
            );
            text_lines.push(
                locales
                    .t(
                        language,
                        "projects:manage:suggest unity migration",
                        &Values::new()
                            .var("currentUnity", current.clone())
                            .var("targetUnity", target.clone()),
                    )
                    .into_owned()
                    .into(),
            );
        }
        MigrationCard::Patch { major } => {
            text_lines.push(
                locales
                    .t(
                        language,
                        "projects:manage:suggest unity patch migration",
                        &Values::new().var("unityMajor", major.clone()),
                    )
                    .into_owned()
                    .into(),
            );
        }
        MigrationCard::China => {
            text_lines.push(
                locales
                    .t(
                        language,
                        "projects:manage:suggest unity china to international migration",
                        &Values::new(),
                    )
                    .into_owned()
                    .into(),
            );
        }
    }
    let button = Button::new(
        "alcom-manage-migrate",
        locales.t(
            language,
            "projects:manage:button:unity migrate",
            &Values::new(),
        ),
    )
    .variant(ButtonVariant::GhostDestructive)
    .on_click(on_manage_click(&weak, move |manage, cx| {
        manage.start_migration(target_version.clone(), may_use_china_variant, language, cx);
    }))
    .build(theme);
    card_row(theme, text_lines, button)
}

/// The package list card: heading, progress bar, bulk card and table.
fn list_card(
    manage: &mut ManageScreen,
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    loading: bool,
    cx: &mut Context<ProjectsView>,
) -> Div {
    let weak = cx.entity().downgrade();
    // The old `CardContent` carries `p-2 compact:p-1`
    // (-package-list-card.tsx:289).
    let mut card = Card::new().padding(if theme.compact {
        theme.spacing.sp_1
    } else {
        theme.spacing.sp_2
    });

    // The heading: title, refresh, search, upgrade-all split, the
    // reinstall-all ellipsis and the package filters button.
    card = card.child(heading(manage, theme, locales, language, loading, cx));

    // The progress + cancel bar while an operation runs (the generic
    // plumbing's feedback: spinner, announced progress text, cancel).
    if let Some(op) = manage.op.as_ref()
        && !matches!(op.phase, OpPhase::Confirming)
    {
        let spinner = Button::icon_only("alcom-manage-progress-spinner")
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::Icon)
            .disabled(true)
            .icon(
                ButtonIcon::new(
                    svg_bytes(Icon::LoaderCircle, theme.colors.accent_foreground),
                    px(16.0),
                    theme.colors.accent_foreground,
                )
                .spinning(true),
            )
            .build(theme);
        let cancel = Button::new(
            "alcom-manage-cancel",
            locales.t(language, "general:button:cancel", &Values::new()),
        )
        .variant(ButtonVariant::Ghost)
        .size(ButtonSize::Sm)
        .on_click(on_manage_click(&weak, |manage, cx| {
            manage.cancel_operation(cx);
            cx.notify();
        }))
        .build(theme);
        let progress = match op.progress.as_ref() {
            Some(text) => div().child(text.clone()),
            None => div(),
        };
        let bar = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(theme.spacing.sp_2)
            .px(theme.spacing.sp_2)
            .py(px(4.0))
            .child(spinner)
            .child(progress)
            .child(div().flex_1())
            .child(cancel);
        card = card.child(bar);
    }

    // The bulk card: collapsed (zero-height overflow-hidden) while nothing
    // is selected, mirroring the old grid's `0fr` row.
    let mode = manage.bulk_mode();
    let count = manage.selected_ids().len();
    let bulk = bulk_card(manage, theme, locales, language, &mode, count, cx);
    if mode.has_packages {
        card = card.child(bulk);
    } else {
        card = card.child(div().h(px(0.0)).overflow_hidden().child(bulk));
    }

    // The table carries the hidden-packages disclosure between the
    // visible and the hidden rows (the old table's layout).
    card = card.child(table(manage, theme, locales, language, cx));

    card.build(theme).flex_1()
}

/// The heading row: title, refresh button, search field, upgrade-all
/// split, the reinstall-all ellipsis and the package filters button.
fn heading(
    manage: &mut ManageScreen,
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    loading: bool,
    cx: &mut Context<ProjectsView>,
) -> Div {
    let weak = cx.entity().downgrade();
    let spacing = &theme.spacing;

    let title = div()
        .pl(spacing.sp_2)
        .font_weight(FontWeight::BOLD)
        .text_size(theme.typography.base)
        .child(
            locales
                .t(language, "projects:manage:manage packages", &Values::new())
                .into_owned(),
        );

    // The old refresh button: `disabled={isLoading || backgroundLoading}`
    // with the spinner on either.
    let refresh_busy = loading || manage.background_loading;

    let refresh = Button::icon_only("alcom-manage-refresh")
        .variant(ButtonVariant::Ghost)
        .size(ButtonSize::Icon)
        .icon(
            ButtonIcon::new(
                svg_bytes(Icon::RefreshCw, theme.colors.accent_foreground),
                px(20.0),
                theme.colors.accent_foreground,
            )
            .spinning(refresh_busy),
        )
        .disabled(refresh_busy)
        .on_click(on_manage_click(&weak, |manage, cx| {
            manage.load(cx);
        }))
        .build(theme);

    // The search field: the projects view's input handler routes the
    // keystrokes to the focused field (the manage search when open).
    let search_fh = manage
        .search_fh
        .get_or_insert_with(|| cx.focus_handle())
        .clone();
    // Unslotted (-package-list-card.tsx:587): the box's own `compact:h-8`
    // applies.
    let field = search_field(theme, locales, language, &manage.search, &search_fh, false);
    let search = div().flex_1().child(FocusedFieldElement::new(
        search_fh,
        cx.entity().clone(),
        field,
    ));

    // The upgrade-all split button.
    let upgrade_all = upgrade_all_button(manage, theme, locales, language, loading, cx);

    // Finding F4: probe-window anchor (the old `DropdownMenu`).
    let reinstall_probe = MenuProbe::new("manage-reinstall-trigger");

    // The reinstall-all ellipsis menu trigger: the old button opens a
    // dropdown with the single `reinstallAll` action.
    let reinstall_all = Button::icon_only("alcom-manage-reinstall-all")
        .variant(ButtonVariant::Ghost)
        .size(ButtonSize::Icon)
        .icon(ButtonIcon::new(
            svg_bytes(Icon::Ellipsis, theme.colors.accent_foreground),
            px(20.0),
            theme.colors.accent_foreground,
        ))
        .on_click(reinstall_probe.click(&weak, |manage, bounds, cx| {
            manage.reinstall_menu_below = bounds;
            cx.notify();
        }))
        .build(theme);

    // Finding F4: probe-window anchor (the old `DropdownMenu`).
    let filters_probe = MenuProbe::new("manage-filters-trigger");

    // The package filters button: the menu lives in `menus`.
    let filters = Button::new(
        "alcom-manage-filters",
        locales.t(
            language,
            "projects:manage:button:package filters",
            &Values::new(),
        ),
    )
    .variant(ButtonVariant::Default)
    .on_click(filters_probe.click(&weak, |manage, bounds, cx| {
        manage.filter_menu_below = bounds;
        cx.notify();
    }))
    .build(theme);

    div()
        .flex()
        .flex_row()
        .items_center()
        .gap(spacing.sp_2)
        .child(title)
        .child(refresh)
        .child(search)
        .child(upgrade_all)
        .child(reinstall_probe.wrap(reinstall_all))
        .child(filters_probe.wrap(filters))
}

/// The upgrade-all `SplitButton`: one available action renders as a plain
/// success button, several as the main button plus a chevron menu (the
/// menu lists every available action, the old `SplitButton`'s dropdown).
fn upgrade_all_button(
    manage: &mut ManageScreen,
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    loading: bool,
    cx: &mut Context<ProjectsView>,
) -> Div {
    let weak = cx.entity().downgrade();
    let actions = manage.upgrade_all_actions();
    let Some(main) = actions.first().copied() else {
        return div();
    };
    let label = upgrade_all_label(main, locales, language);
    let button = Button::new("alcom-manage-upgrade-all", label)
        .variant(ButtonVariant::Success)
        .rounded_right_none()
        .disabled(loading)
        .on_click(on_manage_click(&weak, move |manage, cx| {
            if let Some(operation) = upgrade_all_operation(&manage.rows, main) {
                manage.request_operation(operation, cx);
            }
        }))
        .build(theme);
    if actions.len() > 1 {
        // Finding F4: probe-window anchor (the old `SplitButton`'s
        // menu). The chevron half carries it (rendered in `menus`); a
        // default-size Button over the svg: 40x36 at parity (the base's
        // `has-[>svg]:px-3` gives the 12px padding).
        let upgrade_all_probe = MenuProbe::new("manage-upgrade-all-chevron");
        let chevron = Button::icon_only("alcom-manage-upgrade-all-chevron")
            .variant(ButtonVariant::Success)
            .size(ButtonSize::Default)
            .px(theme.spacing.sp_3, theme.spacing.sp_3)
            .icon(ButtonIcon::new(
                svg_bytes(Icon::ChevronDown, theme.colors.accent_foreground),
                px(16.0),
                theme.colors.accent_foreground,
            ))
            .on_click(upgrade_all_probe.click(&weak, |manage, bounds, cx| {
                manage.upgrade_all_menu_below = bounds;
                cx.notify();
            }))
            .rounded_left_none()
            .build(theme);
        split_pair(theme, button, upgrade_all_probe.wrap(chevron))
    } else {
        div().flex().flex_row().child(button)
    }
}

/// The upgrade-all action's label.
fn upgrade_all_label(kind: LatestKey, locales: &LocaleSet, language: Language) -> SharedString {
    let key = match kind {
        LatestKey::Stable => "projects:manage:button:upgrade all stable",
        LatestKey::NonBreaking => "projects:manage:button:upgrade all non-breaking",
        LatestKey::Prerelease => "projects:manage:button:upgrade all prerelease",
    };
    locales.t(language, key, &Values::new()).into_owned().into()
}

/// The bulk-update card (`BulkUpdateCard`).
fn bulk_card(
    manage: &mut ManageScreen,
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    mode: &BulkUpdateMode,
    count: usize,
    cx: &mut Context<ProjectsView>,
) -> Div {
    let weak = cx.entity().downgrade();
    let spacing = &theme.spacing;
    // The old card: `mt-2 p-2 flex flex-row gap-2 flex-wrap bg-secondary
    // text-secondary-foreground` — the kit `Card` forces `bg-card`, so
    // the secondary face renders as a plain rounded box.
    let mut row = div()
        .flex()
        .flex_row()
        .items_center()
        // The old card: `mt-2 compact:mt-1.5 … p-2 compact:p-1 … gap-2
        // compact:gap-1` (-package-list-card.tsx:967).
        .gap(if theme.compact {
            spacing.sp_1
        } else {
            spacing.sp_2
        })
        .flex_wrap()
        .mt(if theme.compact {
            spacing.sp_1_5
        } else {
            spacing.sp_2
        })
        .p(if theme.compact {
            spacing.sp_1
        } else {
            spacing.sp_2
        })
        .rounded(theme.radii.lg)
        .border(spacing.h_px)
        .border_color(theme.colors.border)
        .bg(theme.colors.secondary)
        .text_color(theme.colors.secondary_foreground);

    // The install split: every available action renders as its own button
    // (the old `SplitButton` collapses to one when only a single action
    // exists; the kit has no split widget).
    let actions = manage.bulk_install_actions(mode);
    for kind in actions.iter().copied() {
        let label = bulk_label(kind, locales, language);
        row = row.child(bulk_button(theme, &label, kind, cx));
    }
    if mode.can_reinstall_or_remove {
        let label = locales.t(
            language,
            "projects:manage:button:reinstall selected",
            &Values::new(),
        );
        row = row.child(
            Button::new("alcom-manage-bulk-reinstall", label)
                .variant(ButtonVariant::Secondary)
                .on_click(on_manage_click(&weak, |manage, cx| {
                    let ids = manage.selected_ids();
                    manage.request_operation(bulk_reinstall_operation(&ids), cx);
                }))
                .build(theme),
        );
        let label = locales.t(
            language,
            "projects:manage:button:uninstall selected",
            &Values::new(),
        );
        row = row.child(
            Button::new("alcom-manage-bulk-remove", label)
                .variant(ButtonVariant::Destructive)
                .on_click(on_manage_click(&weak, |manage, cx| {
                    let ids = manage.selected_ids();
                    manage.request_operation(bulk_remove_operation(&ids), cx);
                }))
                .build(theme),
        );
    }
    let clear_label = locales
        .t(
            language,
            "projects:manage:button:clear selection",
            &Values::new(),
        )
        .to_string();
    let count_label = locales
        .t(
            language,
            "projects:manage:n packages selected",
            &Values::new().count(count as i64),
        )
        .to_string();
    row = row.child(
        Button::new(
            "alcom-manage-bulk-clear",
            format!("{clear_label} ({count_label})"),
        )
        .variant(ButtonVariant::Warning)
        .on_click(on_manage_click(&weak, |manage, cx| {
            manage.selected.clear();
            manage.anchor = None;
            cx.notify();
        }))
        .build(theme),
    );

    row
}

/// One bulk-install action's label.
fn bulk_label(kind: LatestKey, locales: &LocaleSet, language: Language) -> SharedString {
    let key = match kind {
        LatestKey::Stable => "projects:manage:button:install selected stable latest",
        LatestKey::NonBreaking => "projects:manage:button:install selected non-breaking",
        LatestKey::Prerelease => "projects:manage:button:install selected prerelease",
    };
    locales.t(language, key, &Values::new()).into_owned().into()
}

/// A bulk-install action button.
fn bulk_button(
    theme: &Theme,
    label: &SharedString,
    kind: LatestKey,
    cx: &mut Context<ProjectsView>,
) -> Stateful<Div> {
    let weak = cx.entity().downgrade();
    Button::new(
        ElementId::Name(SharedString::from(format!(
            "alcom-manage-bulk-install-{kind:?}"
        ))),
        label.clone(),
    )
    .variant(ButtonVariant::Success)
    .on_click(on_manage_click(&weak, move |manage, cx| {
        let ids = manage.selected_ids();
        if let Some(operation) = bulk_install_operation(&manage.rows, &ids, kind) {
            manage.request_operation(operation, cx);
        }
    }))
    .build(theme)
}

/// The hidden-packages disclosure row.
fn hidden_row(
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    hidden: usize,
    show_hidden: bool,
    cx: &mut Context<ProjectsView>,
) -> Stateful<Div> {
    let weak = cx.entity().downgrade();
    let label = locales
        .t(language, "projects:manage:hidden packages", &Values::new())
        .to_string();
    div()
        .id("alcom-manage-hidden-row")
        .flex()
        .flex_row()
        .items_center()
        .gap(theme.spacing.sp_2)
        .px(theme.spacing.sp_2)
        // The old hidden-row cells: `p-3.5 compact:py-1`
        // (-package-list-card.tsx:374/:383).
        .py(if theme.compact {
            theme.spacing.sp_1
        } else {
            px(6.0)
        })
        .bg(theme
            .colors
            .secondary
            .opacity(theme.effects.hidden_row_bg_alpha))
        .hover(|style| {
            style.bg(theme
                .colors
                .secondary
                .opacity(theme.effects.hidden_row_hover_bg_alpha))
        })
        .cursor_pointer()
        .on_click(on_manage_click(&weak, |manage, cx| {
            manage.show_hidden = !manage.show_hidden;
            cx.notify();
        }))
        .child(icon(
            if show_hidden {
                Icon::ChevronDown
            } else {
                Icon::ChevronRight
            },
            theme.colors.accent_foreground,
            px(16.0),
        ))
        .child(format!("{label} ({hidden})"))
}

// ---------------------------------------------------------------------------
// Table
// ---------------------------------------------------------------------------

/// The package table: the header row and the visible rows.
fn table(
    manage: &mut ManageScreen,
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    cx: &mut Context<ProjectsView>,
) -> Div {
    let colors = &theme.colors;

    // The header mirrors the row's six columns: the old `<tr>` carries an
    // empty checkbox `<th>`, the four `TABLE_HEAD` labels, and an empty
    // actions `<th>` (-package-list-card.tsx:314-337). The th cells are
    // `px-2.5 py-1.5` with a `border-b border-primary`: 12px padding + a
    // 24px line + the 1px rule = 37px tall; gpui truncates fractional
    // boxes where the old rows round up, so the height is the integer.
    let header = div()
        .flex()
        .flex_row()
        .items_center()
        .h(px(37.0))
        .border_b(theme.spacing.h_px)
        .border_color(colors.primary)
        .bg(colors.secondary)
        .child(div().w(px(36.0)))
        .child(header_cell(
            "alcom-manage-th-package",
            theme,
            locales,
            language,
            "projects:manage:package",
            None,
        ))
        .child(header_cell(
            "alcom-manage-th-installed",
            theme,
            locales,
            language,
            "projects:manage:installed",
            Some(px(220.0)),
        ))
        .child(header_cell(
            "alcom-manage-th-latest",
            theme,
            locales,
            language,
            "projects:manage:latest",
            Some(px(128.0)),
        ))
        .child(header_cell(
            "alcom-manage-th-source",
            theme,
            locales,
            language,
            "general:source",
            Some(px(128.0)),
        ))
        .child(div().w(px(100.0)));

    // The rows scroll inside the table (the old `ScrollArea`); the header
    // stays outside this scroll div so it stays pinned (the old sticky
    // `thead`, gpui has no CSS `position: sticky`).
    let mut rows = div()
        .id("alcom-manage-rows-scroll")
        .flex()
        .flex_col()
        .w_full()
        .flex_1()
        .overflow_y_scroll();
    let visible = manage.visible_indices();
    for (position, index) in visible.iter().enumerate() {
        rows = rows.child(row(manage, theme, locales, language, *index, position, cx));
    }
    // The disclosure sits between the visible and the hidden rows (the
    // old table's layout); the expanded hidden rows continue the zebra
    // positions, the disclosure counting as its slot.
    if manage.total_hidden_count() > 0 {
        let hidden = manage.hidden_count();
        let show_hidden = manage.show_hidden;
        rows = rows.child(hidden_row(
            theme,
            locales,
            language,
            hidden,
            show_hidden,
            cx,
        ));
        if show_hidden {
            let hidden_indices = manage.hidden_indices();
            let base = visible.len() + 1;
            for (offset, index) in hidden_indices.into_iter().enumerate() {
                rows = rows.child(row(
                    manage,
                    theme,
                    locales,
                    language,
                    index,
                    base + offset,
                    cx,
                ));
            }
        }
    }

    // The old table wrapper is `ScrollableCardTable`: `mt-2
    // compact:mt-1.5 h-full rounded-md` — a bordered card around the
    // scroll area (-package-list-card.tsx:310).
    div()
        .flex()
        .flex_col()
        .w_full()
        .flex_1()
        .mt(if theme.compact {
            theme.spacing.sp_1_5
        } else {
            theme.spacing.sp_2
        })
        .rounded(theme.radii.md)
        .border(theme.spacing.h_px)
        .border_color(colors.border)
        .bg(colors.card)
        .overflow_hidden()
        .child(header)
        .child(rows)
}

/// One table header cell.
fn header_cell(
    id: &str,
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    key: &str,
    width: Option<Pixels>,
) -> Stateful<Div> {
    let mut cell = div()
        .id(ElementId::Name(SharedString::from(id)))
        .px(theme.spacing.sp_2_5)
        .text_size(theme.typography.sm)
        .font_weight(FontWeight::MEDIUM)
        .child(locales.t(language, key, &Values::new()).into_owned());
    match width {
        Some(width) => cell = cell.w(width),
        // The package column grows to match the row's `flex_1` name cell.
        None => cell = cell.flex_1(),
    }
    cell
}

/// One package row (`PackageRow`).
fn row(
    manage: &mut ManageScreen,
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    index: usize,
    position: usize,
    cx: &mut Context<ProjectsView>,
) -> Div {
    let colors = &theme.colors;
    let row_data = manage.rows[index].clone();
    let weak = cx.entity().downgrade();

    let selected = manage.selected.contains(&row_data.id);
    let available = manage.row_bulk_available(&row_data);
    let row_id = row_data.id.clone();

    // The checkbox cell.
    let check = Checkbox::new(
        SharedString::from(format!("alcom-manage-check-{row_id}")),
        selected,
    )
    .disabled(!available)
    .on_change_with_modifiers({
        let weak = weak.clone();
        let row_id = row_id.clone();
        move |checked, modifiers, _window, app| {
            if let Some(view) = weak.upgrade() {
                view.update(app, |view, cx| {
                    if let Some(manage) = view.manage.as_mut() {
                        if modifiers.shift {
                            // the old shift branch runs the range
                            // regardless of the checkbox's state
                            manage.toggle_selection(index, true);
                        } else if checked != manage.selected.contains(&row_id) {
                            manage.toggle_selection(index, false);
                        }
                    }
                    cx.notify();
                });
            }
        }
    })
    .build(theme);

    // The name cell: dimmed while the package is not installed. The old td
    // is `overflow-hidden max-w-80 text-ellipsis`
    // (-package-list-card.tsx:1209) — the column is capped at 320px and long
    // text ellipsizes. (The old description Tooltip is a kit-wide skip:
    // alcom-gpui has no Tooltip widget yet.)
    let mut name_inner = div()
        .flex()
        .flex_col()
        .max_w(px(320.0))
        .overflow_hidden()
        // The old name block is `-my-1`: its two lines (24 + 20) collapse
        // to 36 so the row stays 60px (-package-list-card.tsx:1213).
        .my(px(-4.0))
        .child(
            div()
                .text_size(theme.typography.base)
                .line_height(theme.typography.line_base())
                .truncate()
                .child(row_data.display_name.clone()),
        );
    if !theme.compact {
        // The old id `<p>` is `compact:hidden`
        // (-package-list-card.tsx:1216).
        name_inner = name_inner.child(
            div()
                .text_size(theme.typography.sm)
                .line_height(theme.typography.line_sm())
                .opacity(theme.effects.row_muted_opacity)
                .truncate()
                .child(row_data.id.clone()),
        );
    }
    if row_data.installed.is_none() {
        name_inner = name_inner.opacity(theme.effects.row_muted_opacity);
    }
    // The cell takes the column's flex_1 share (586px at parity); the old
    // `max-w-80` caps only the inner text block, not the column.
    let name = div().flex().flex_1().min_w(px(0.0)).child(name_inner);

    // The installed-version trigger: opens the row's version menu.
    let installed_yanked = row_data
        .installed
        .as_ref()
        .map(|installed| installed.yanked)
        .unwrap_or(false);
    let installed_label: SharedString = match &row_data.installed {
        Some(installed) => {
            let version = to_version_string(&installed.version);
            if installed.yanked {
                format!(
                    "{version} {}",
                    locales.t(language, "projects:manage:yanked", &Values::new())
                )
                .into()
            } else {
                version.into()
            }
        }
        None => locales
            .t(language, "projects:manage:none", &Values::new())
            .into_owned()
            .into(),
    };
    // Finding F4: row-local probe-window anchor (the old radix
    // `Select`).
    let version_probe = MenuProbe::new(format!("manage-row-version-{row_id}"));

    let installed_trigger = div()
        .id(ElementId::Name(SharedString::from(format!(
            "alcom-manage-version-{row_id}"
        ))))
        .w(px(200.0))
        // Old radix SelectTrigger (select.tsx:38): `h-9 compact:h-8`,
        // `px-3`, `bg-transparent dark:bg-input/30`, `shadow-xs`.
        .h(if theme.compact {
            theme.spacing.h_8
        } else {
            theme.spacing.h_9
        })
        .px(theme.spacing.sp_3)
        .rounded(theme.radii.md)
        .border(theme.spacing.h_px)
        .border_color(colors.border.opacity(theme.effects.soft_border_alpha))
        .bg(crate::widgets::field_background(theme))
        .shadow(vec![crate::widgets::tinted_shadow(
            &theme.shadows.xs,
            colors.derived_shadow_xs,
            1.0,
        )])
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(theme.spacing.sp_2)
        .cursor_pointer()
        .text_color(if installed_yanked {
            colors.destructive
        } else if row_data.installed.is_none() {
            colors
                .muted_foreground
                .opacity(theme.effects.muted_text_alpha)
        } else {
            colors.foreground
        })
        .on_click(version_probe.click(&weak, {
            let row_id = row_id.clone();
            move |manage, bounds, cx| {
                manage.version_menu_below = bounds.map(|bounds| (row_id.clone(), bounds));
                cx.notify();
            }
        }))
        .child(div().child(installed_label))
        .child(icon(Icon::ChevronDown, colors.accent_foreground, px(16.0)));

    // The latest cell.
    let latest: Div = match &row_data.latest {
        PackageLatestInfo::None => div()
            .w(px(128.0))
            .px(theme.spacing.sp_2_5)
            .text_color(colors.muted_foreground)
            .child(
                locales
                    .t(language, "projects:manage:none", &Values::new())
                    .into_owned(),
            ),
        PackageLatestInfo::Contains { pkg, .. } => div()
            .w(px(128.0))
            .px(theme.spacing.sp_2_5)
            .child(to_version_string(&pkg.base.version)),
        PackageLatestInfo::Upgradable { pkg, .. } => {
            let version = to_version_string(&pkg.base.version);
            let pkg_id = row_data.id.clone();
            // The old upgrade button is `w-full h-full px-2 py-1` in the
            // `px-2.5` cell, but at parity it measures 34px (py-1 + border
            // + one text-base line), centered in the row rather than
            // stretched. Composed as a styled div rather than the kit
            // Button. The click path is the shared `row_install_operation`
            // (unchanged).
            let hover_border = colors
                .success
                .opacity(theme.effects.hover_border_soft_alpha);
            let hover_text = colors.success.opacity(theme.effects.hover_text_soft_alpha);
            div()
                .w(px(128.0))
                .px(theme.spacing.sp_2_5)
                .flex()
                .flex_row()
                .items_center()
                .child(
                    div()
                        .id(ElementId::Name(SharedString::from(format!(
                            "alcom-manage-upgrade-{pkg_id}"
                        ))))
                        .w_full()
                        .h(if theme.compact {
                            theme.spacing.h_8
                        } else {
                            px(34.0)
                        })
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(theme.spacing.sp_2)
                        .px(theme.spacing.sp_2)
                        .py(theme.spacing.sp_1)
                        .rounded(theme.radii.md)
                        .border(theme.spacing.h_px)
                        .border_color(colors.success)
                        .text_color(colors.success)
                        .text_size(theme.typography.base)
                        .font_weight(FontWeight::NORMAL)
                        .hover(move |style| style.border_color(hover_border).text_color(hover_text))
                        .cursor_pointer()
                        .on_click(on_manage_click(&weak, move |manage, cx| {
                            if let Some(row) =
                                manage.rows.iter().find(|row| row.id == pkg_id).cloned()
                                && let Some(operation) = row_install_operation(&row)
                            {
                                manage.request_operation(operation, cx);
                            }
                        }))
                        .child(icon(Icon::CircleArrowUp, colors.success, px(16.0)))
                        .child(version),
                )
        }
    };

    // The source cell.
    let source = match row_data.visible_sources.len() {
        0 => {
            if row_data.is_there_source {
                locales
                    .t(
                        language,
                        "projects:manage:source not selected",
                        &Values::new(),
                    )
                    .to_string()
            } else {
                locales
                    .t(language, "projects:manage:none", &Values::new())
                    .to_string()
            }
        }
        1 => row_data.visible_sources[0].clone(),
        _ => locales
            .t(language, "projects:manage:multiple sources", &Values::new())
            .to_string(),
    };

    // The action buttons: remove or install, plus the row menu.
    let mut actions = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(theme.spacing.sp_2)
        .w(px(100.0))
        .px(theme.spacing.sp_2_5);
    if row_data.installed.is_some() {
        let pkg_id = row_data.id.clone();
        actions = actions.child(
            Button::icon_only(ElementId::Name(SharedString::from(format!(
                "alcom-manage-remove-{pkg_id}"
            ))))
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::Icon)
            .icon(ButtonIcon::new(
                svg_bytes(Icon::CircleMinus, colors.destructive),
                px(20.0),
                colors.destructive,
            ))
            .on_click(on_manage_click(&weak, move |manage, cx| {
                if let Some(row) = manage.rows.iter().find(|row| row.id == pkg_id).cloned() {
                    manage.request_operation(row_remove_operation(&row), cx);
                }
            }))
            .build(theme),
        );
    } else {
        let pkg_id = row_data.id.clone();
        let disabled = matches!(row_data.latest, PackageLatestInfo::None);
        actions = actions.child(
            Button::icon_only(ElementId::Name(SharedString::from(format!(
                "alcom-manage-install-{pkg_id}"
            ))))
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::Icon)
            .disabled(disabled)
            .icon(ButtonIcon::new(
                svg_bytes(Icon::CirclePlus, colors.secondary_foreground),
                px(20.0),
                colors.secondary_foreground,
            ))
            .on_click(on_manage_click(&weak, move |manage, cx| {
                if let Some(row) = manage.rows.iter().find(|row| row.id == pkg_id).cloned()
                    && let Some(operation) = row_install_operation(&row)
                {
                    manage.request_operation(operation, cx);
                }
            }))
            .build(theme),
        );
    }
    let pkg_id = row_data.id.clone();
    // Finding F4: row-local probe-window anchor (the old `DropdownMenu`).
    let row_menu_probe = MenuProbe::new(format!("manage-row-menu-{pkg_id}"));

    let row_menu = Button::icon_only(ElementId::Name(SharedString::from(format!(
        "alcom-manage-row-menu-{pkg_id}"
    ))))
    .variant(ButtonVariant::Ghost)
    .size(ButtonSize::Icon)
    .icon(ButtonIcon::new(
        svg_bytes(Icon::Ellipsis, colors.accent_foreground),
        px(20.0),
        colors.accent_foreground,
    ))
    .on_click(row_menu_probe.click(&weak, {
        let pkg_id = pkg_id.clone();
        move |manage, bounds, cx| {
            manage.row_menu = bounds.map(|bounds| (pkg_id.clone(), bounds));
            cx.notify();
        }
    }))
    .build(theme);
    actions = actions.child(row_menu_probe.wrap(row_menu));

    let mut row = div()
        .flex()
        .flex_row()
        .items_center()
        // The old cells: `px-2.5 py-3 compact:py-1`
        // (-package-list-card.tsx:1154); each cell carries its own `px`.
        .py(if theme.compact {
            theme.spacing.sp_1
        } else {
            px(12.0)
        })
        .child(div().w(px(36.0)).flex().justify_center().child(check))
        .child(name)
        .child(
            div()
                .w(px(220.0))
                .px(theme.spacing.sp_2_5)
                .flex()
                .flex_row()
                .items_center()
                .child(version_probe.wrap(installed_trigger)),
        )
        .child(latest)
        .child(
            div()
                .w(px(128.0))
                .px(theme.spacing.sp_2_5)
                .overflow_hidden()
                // The old source `<p>` sits in an inline-flex tooltip
                // trigger: one max-content line that overflows the cell
                // padding, clipped by the `overflow-hidden` td.
                .child(div().whitespace_nowrap().child(source)),
        )
        .child(actions);
    if position % 2 == 1 {
        row = row.bg(colors.secondary.opacity(theme.effects.zebra_row_bg_alpha));
    }
    row
}

/// A theme-tokens icon element.
pub(crate) fn icon(icon: Icon, color: gpui::Rgba, size: Pixels) -> Div {
    div().w(size).h(size).child(
        svg()
            .data(&svg_bytes(icon, color))
            .text_color(color)
            .w_full()
            .h_full(),
    )
}

/// The re-check spinner icon: the old `{rechecking && <LoaderCircle
/// className="size-4 animate-spin" …/>}` — shown while the re-check button
/// is disabled and the refresh runs.
pub(crate) fn recheck_spinner(theme: &Theme) -> ButtonIcon {
    ButtonIcon::new(
        svg_bytes(Icon::LoaderCircle, theme.colors.primary_foreground),
        theme.spacing.sp_4,
        theme.colors.primary_foreground,
    )
    .spinning(true)
}

/// The old `WarningMessage` row: a warning icon beside a `text-sm`
/// paragraph, `mt-2` below the preceding content — the re-check dialogs'
/// "still not found" line.
fn warning_row(
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    key: &str,
    values: &Values,
) -> Div {
    div()
        .mt(theme.spacing.sp_2)
        .flex()
        .flex_row()
        .gap(theme.spacing.sp_2)
        .child(div().flex_shrink_0().child(icon(
            Icon::CircleAlert,
            theme.colors.warning,
            theme.spacing.sp_5,
        )))
        .child(
            div()
                .text_size(theme.typography.sm)
                .whitespace_normal()
                .child(rich(theme, locales, language, key, values)),
        )
}

// ---------------------------------------------------------------------------
// Operation builders (the old `packageChange.mutate` call sites)
// ---------------------------------------------------------------------------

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

/// The upgrade-all selection (the old `onUpgradeAllRequest`): every row's
/// `latestKey` bucket, keeping only the upgradable ones.
pub fn upgrade_all_operation(
    rows: &[PackageRowInfo],
    kind: LatestKey,
) -> Option<RequestedOperation> {
    let mut packages = Vec::new();
    let mut has_unity_incompatible_latest = false;
    for row in rows {
        let latest = kind.latest_for(row);
        if let PackageLatestInfo::Upgradable {
            pkg,
            has_unity_incompatible_latest: incompatible,
        } = latest
        {
            packages.push(pkg.clone());
            has_unity_incompatible_latest |= *incompatible;
        }
    }
    if packages.is_empty() {
        return None;
    }
    Some(RequestedOperation::UpgradeAll {
        has_unity_incompatible_latest,
        packages,
        prerelease_preference: kind.prerelease_preference(),
    })
}

/// The bulk-install selection (the old `bulkInstallOrUpgradeAll`): every
/// selected id's `latestKey` bucket, skipping the not-installable ones.
pub fn bulk_install_operation(
    rows: &[PackageRowInfo],
    ids: &[String],
    kind: LatestKey,
) -> Option<RequestedOperation> {
    let mut packages = Vec::new();
    let mut has_unity_incompatible_latest = false;
    for id in ids {
        let Some(row) = rows.iter().find(|row| &row.id == id) else {
            continue;
        };
        let latest = kind.latest_for(row);
        match latest {
            PackageLatestInfo::Contains {
                pkg,
                has_unity_incompatible_latest: incompatible,
            }
            | PackageLatestInfo::Upgradable {
                pkg,
                has_unity_incompatible_latest: incompatible,
            } => {
                packages.push(pkg.clone());
                has_unity_incompatible_latest |= *incompatible;
            }
            PackageLatestInfo::None => {
                log::error!("bulk install skipped {id}: not installable");
            }
        }
    }
    if packages.is_empty() {
        return None;
    }
    Some(RequestedOperation::BulkInstalled {
        has_unity_incompatible_latest,
        packages,
        prerelease_preference: kind.prerelease_preference(),
    })
}

/// The bulk reinstall (the old `bulkReinstallAll`).
pub fn bulk_reinstall_operation(ids: &[String]) -> RequestedOperation {
    RequestedOperation::BulkReinstalled {
        package_ids: ids.to_vec(),
    }
}

/// The bulk removal (the old `bulkRemoveAll`).
pub fn bulk_remove_operation(ids: &[String]) -> RequestedOperation {
    RequestedOperation::BulkRemoved {
        package_ids: ids.to_vec(),
    }
}

// ---------------------------------------------------------------------------
// Menus
// ---------------------------------------------------------------------------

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

/// The project menu's item label: the forget entry's ja translation
/// carries a `<br>` the old `<Trans>` renders as a line break
/// (`transKeepBasicHtmlNodesFor` keeps `br`), so it goes through the
/// rich-text pipeline — the plain text carries the break as `\n`; every
/// other label is the plain translation.
pub fn project_menu_label(locales: &LocaleSet, language: Language, key: &'static str) -> String {
    if key == "projects:menuitem:forget unity path" {
        locales
            .translate_rich(language, key, &Values::new())
            .to_plain_text()
    } else {
        locales.t(language, key, &Values::new()).into_owned()
    }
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
    classic: bool,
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
        if !classic
            && let Some(data) = manage.load.data()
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
            let base = if classic {
                MenuItem::new(project_menu_label(locales, language, key))
            } else {
                crate::projects::row_actions::project_action(locales, language, key)
            };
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

    // The upgrade-all split's dropdown: every available action.
    if let Some(trigger) = manage.upgrade_all_menu_below {
        manage.upgrade_all_handles.clear();
        let actions = manage.upgrade_all_actions();
        let mut items = Vec::with_capacity(actions.len());
        for kind in actions {
            manage.upgrade_all_handles.push(cx.focus_handle());
            let label = upgrade_all_label(kind, locales, language);
            items.push(
                MenuItem::new(label).on_select(on_view_action(&weak, move |view, cx| {
                    if let Some(manage) = view.manage.as_mut()
                        && let Some(operation) = upgrade_all_operation(&manage.rows, kind)
                    {
                        manage.request_operation(operation, cx);
                    }
                })),
            );
        }
        menu_panel(
            &mut menus,
            &weak,
            "alcom-manage-upgrade-all",
            items,
            &manage.upgrade_all_handles,
            trigger,
            false,
            theme,
            |manage| manage.upgrade_all_menu_below = None,
        );
    }

    // The reinstall-all dropdown: the single `reinstallAll` action.
    if let Some(trigger) = manage.reinstall_menu_below {
        manage.reinstall_handles.clear();
        manage.reinstall_handles.push(cx.focus_handle());
        let mut reinstall_item = MenuItem::new(locales.t(
            language,
            "projects:manage:button:reinstall all",
            &Values::new(),
        ));
        if manage.is_loading() {
            reinstall_item = reinstall_item.disabled();
        }
        let items = vec![reinstall_item.on_select(on_view_action(&weak, |view, cx| {
            if let Some(manage) = view.manage.as_mut() {
                manage.request_operation(RequestedOperation::ReinstallAll, cx);
            }
        }))];
        menu_panel(
            &mut menus,
            &weak,
            "alcom-manage-reinstall-all",
            items,
            &manage.reinstall_handles,
            trigger,
            false,
            theme,
            |manage| manage.reinstall_menu_below = None,
        );
    }

    // The package filters menu: the repository toggles and the
    // prerelease setting (the old `DropdownMenuLabel` sections and `<hr>`
    // render as inert items).
    if let Some(trigger) = manage.filter_menu_below {
        manage.filter_handles.clear();
        let mut items: Vec<MenuItem> = Vec::new();
        let repositories = manage.load.data().map(|data| data.repositories.clone());
        if let Some(repositories) = repositories {
            let hidden: std::collections::HashSet<String> = repositories
                .hidden_user_repositories
                .iter()
                .cloned()
                .collect();
            // One handle per pushed item, in order: the disabled
            // "repository filter" label consumes a slot so the repository
            // toggles after it stay positionally aligned.
            manage.filter_handles.push(cx.focus_handle());
            items.push(
                MenuItem::new(locales.t(
                    language,
                    "projects:manage:menu:repository filter",
                    &Values::new(),
                ))
                .disabled(),
            );
            if repositories.use_official_repository {
                let shown = !hidden.contains("com.vrchat.repos.official");
                manage.filter_handles.push(cx.focus_handle());
                items.push(repository_toggle_item(
                    &locales.t(language, "vpm repositories:source:official", &Values::new()),
                    Some("com.vrchat.repos.official"),
                    shown,
                    &weak,
                ));
            }
            if repositories.use_curated_repository {
                let shown = !hidden.contains("com.vrchat.repos.curated");
                manage.filter_handles.push(cx.focus_handle());
                items.push(repository_toggle_item(
                    &locales.t(language, "vpm repositories:source:curated", &Values::new()),
                    Some("com.vrchat.repos.curated"),
                    shown,
                    &weak,
                ));
            }
            let shown = !repositories.hide_local_user_packages;
            manage.filter_handles.push(cx.focus_handle());
            items.push(local_packages_toggle_item(locales, language, shown, &weak));
            // The `<hr>` between the built-in and the user repositories.
            manage.filter_handles.push(cx.focus_handle());
            items.push(MenuItem::new("").disabled());
            for repository in &repositories.user_repositories {
                let shown = !hidden.contains(&repository.id);
                manage.filter_handles.push(cx.focus_handle());
                items.push(repository_toggle_item(
                    &repository.display_name,
                    Some(&repository.id),
                    shown,
                    &weak,
                ));
            }
        }
        // One handle per pushed item, in order (the dropdown pairs
        // positionally): the disabled "other filters" label consumes a slot
        // so the interactive items after it stay aligned.
        manage.filter_handles.push(cx.focus_handle());
        items.push(
            MenuItem::new(locales.t(
                language,
                "projects:manage:menu:other filters",
                &Values::new(),
            ))
            .disabled(),
        );
        let show_prerelease = manage
            .load
            .data()
            .map(|data| data.repositories.show_prerelease_packages)
            .unwrap_or(false);
        manage.filter_handles.push(cx.focus_handle());
        items.push(
            MenuItem::new(format!(
                "{}{}",
                if show_prerelease { "✓ " } else { "" },
                locales.t(language, "settings:show prerelease", &Values::new())
            ))
            .on_select(on_view_action(&weak, move |view, cx| {
                if let Some(manage) = view.manage.as_mut() {
                    let shown = manage
                        .load
                        .data()
                        .map(|data| data.repositories.show_prerelease_packages)
                        .unwrap_or(false);
                    // Turning it off applies directly; turning
                    // it on asks first.
                    manage.set_show_prerelease(!shown);
                    if shown {
                        let env = manage.env.clone();
                        cx.spawn(async move |view, cx| {
                            let result =
                                alcom_core::operations::settings::set_show_prerelease_packages(
                                    &env.io,
                                    &env.settings,
                                    false,
                                )
                                .await;
                            settle_filter_repositories(view, result, false, cx);
                        })
                        .detach();
                    } else {
                        manage.prerelease_confirm = true;
                    }
                }
                cx.notify();
            })),
        );
        menu_panel(
            &mut menus,
            &weak,
            "alcom-manage-filters",
            items,
            &manage.filter_handles,
            trigger,
            false,
            theme,
            |manage| manage.filter_menu_below = None,
        );
    }

    // The row context menu (reinstall / changelog / documentation).
    if let Some((pkg_id, trigger)) = manage.row_menu.clone() {
        let row_data = manage.rows.iter().find(|row| row.id == pkg_id).cloned();
        manage.row_menu_handles.clear();
        let mut items = Vec::new();
        if let Some(row_data) = &row_data {
            let installed = row_data.installed.is_some();
            if !classic {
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
            }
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
            if !installed || (!classic && row_data.visible_sources.is_empty()) {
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
            if !classic && installed {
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

/// Settles a filter persistence: the old `onSettled` invalidation on
/// success — the repositories refetch, plus the package-cache refetch
/// when a repository became newly shown (the old filter-menu close
/// invalidates `environmentPackages` then) — and the thrown-error toast
/// on failure (the old `onError`).
fn settle_filter_repositories(
    view: gpui::WeakEntity<ProjectsView>,
    result: Result<(), alcom_core::error::RustError>,
    reload_packages: bool,
    cx: &mut gpui::AsyncApp,
) {
    if let Some(view) = view.upgrade() {
        view.update(cx, |view, cx| match result {
            Ok(()) => {
                if let Some(manage) = view.manage.as_mut() {
                    manage.refetch_repositories(cx);
                    if reload_packages {
                        manage.refetch_packages(cx);
                    }
                }
            }
            Err(err) => view.push_thrown_error(err, cx),
        });
    }
}

/// A repository filter item: the old `RepositoryMenuItem` — the checkmark
/// prefix marks the shown state; picking toggles the repository.
fn repository_toggle_item(
    name: &str,
    id: Option<&str>,
    shown: bool,
    weak: &gpui::WeakEntity<ProjectsView>,
) -> MenuItem {
    let id = id.map(str::to_string);
    MenuItem::new(format!("{}{name}", if shown { "✓ " } else { "" })).on_select(on_view_action(
        weak,
        move |view, cx| {
            if let Some(manage) = view.manage.as_mut() {
                let env = manage.env.clone();
                let id = id.clone();
                // Picking the item flips the shown state.
                let shown = !shown;
                manage.set_repository_shown(id.as_deref(), shown);
                cx.spawn(async move |view, cx| {
                    let result = match &id {
                        Some(id) if shown => {
                            alcom_core::operations::packages::show_repository(
                                &env.config,
                                &env.packages,
                                id.clone(),
                            )
                            .await
                        }
                        Some(id) => {
                            alcom_core::operations::packages::hide_repository(
                                &env.config,
                                id.clone(),
                            )
                            .await
                        }
                        None => Ok(()),
                    };
                    settle_filter_repositories(view, result, shown, cx);
                })
                .detach();
            }
        },
    ))
}

/// The local-packages filter item: the old `UserLocalRepositoryMenuItem`.
fn local_packages_toggle_item(
    locales: &LocaleSet,
    language: Language,
    shown: bool,
    weak: &gpui::WeakEntity<ProjectsView>,
) -> MenuItem {
    MenuItem::new(format!(
        "{}{}",
        if shown { "✓ " } else { "" },
        locales.t(language, "vpm repositories:source:local", &Values::new())
    ))
    .on_select(on_view_action(weak, move |view, cx| {
        if let Some(manage) = view.manage.as_mut() {
            let env = manage.env.clone();
            // Picking the item flips the shown state; the config
            // stores the hidden state.
            let hide = shown;
            manage.set_hide_local(hide);
            cx.spawn(async move |view, cx| {
                let result = alcom_core::operations::packages::set_hide_local_user_packages(
                    &env.config,
                    hide,
                )
                .await;
                settle_filter_repositories(view, result, false, cx);
            })
            .detach();
        }
    }))
}

// ---------------------------------------------------------------------------
// Dialogs
// ---------------------------------------------------------------------------

/// The three dialogs: the confirm-changes dialog, the missing-dependencies
/// dialog and the show-prerelease confirmation.
pub fn dialogs(
    classic: bool,
    manage: &mut ManageScreen,
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    cx: &mut Context<ProjectsView>,
) -> Vec<Stateful<Div>> {
    let mut dialogs = Vec::new();
    let weak = cx.entity().downgrade();

    // The confirm-changes dialog (`ProjectChangesDialog`).
    if classic && let Some(confirm) = manage.confirm.as_ref() {
        let display_name = |id: &str| {
            manage
                .rows
                .iter()
                .find(|row| row.id == id)
                .map(|row| row.display_name.clone())
                .unwrap_or_else(|| id.to_string())
        };
        let mut content = div().flex().flex_col().gap(theme.spacing.sp_2).child(
            div().text_color(theme.colors.muted_foreground).child(
                locales
                    .t(
                        language,
                        "projects:manage:dialog:confirm changes description",
                        &Values::new(),
                    )
                    .into_owned(),
            ),
        );
        if confirm.breaking {
            content = content.child(warning_box(
                theme,
                locales,
                language,
                "projects:manage:dialog:note breaking changes",
            ));
        }
        if confirm.incompatible {
            content = content.child(warning_box(
                theme,
                locales,
                language,
                "projects:manage:dialog:note incompatibility",
            ));
        }
        // The categorized change rows, separated like the old `<hr>`.
        for (index, (_, members)) in confirm.grouped.iter().enumerate() {
            if index > 0 {
                content = content.child(Separator::new().build(theme).my(theme.spacing.sp_2));
            }
            for display in members {
                content = content.child(change_row(theme, locales, language, display));
            }
        }
        // The conflict sections.
        let version_conflicts: Vec<&(String, TauriConflictInfo)> = confirm
            .changes
            .conflicts
            .iter()
            .filter(|(_, conflict)| !conflict.packages.is_empty())
            .collect();
        let unity_conflicts: Vec<&(String, TauriConflictInfo)> = confirm
            .changes
            .conflicts
            .iter()
            .filter(|(_, conflict)| conflict.unity_conflict)
            .collect();
        if !version_conflicts.is_empty() {
            content = content.child(
                div().text_color(theme.colors.destructive).child(
                    locales
                        .t(
                            language,
                            "projects:manage:dialog:package version conflicts",
                            &Values::new().count(version_conflicts.len() as i64),
                        )
                        .into_owned(),
                ),
            );
            for (pkg_id, conflict) in version_conflicts {
                let other = conflict
                    .packages
                    .iter()
                    .map(|id| display_name(id))
                    .collect::<Vec<_>>()
                    .join(", ");
                content = content.child(
                    div().pl(theme.spacing.sp_2).child(rich(
                        theme,
                        locales,
                        language,
                        "projects:manage:dialog:conflicts with",
                        &Values::new()
                            .var("pkg", display_name(pkg_id))
                            .var("other", other),
                    )),
                );
            }
        }
        if !unity_conflicts.is_empty() {
            content = content.child(
                div().text_color(theme.colors.destructive).child(
                    locales
                        .t(
                            language,
                            "projects:manage:dialog:unity version conflicts",
                            &Values::new().count(unity_conflicts.len() as i64),
                        )
                        .into_owned(),
                ),
            );
            for (pkg_id, _) in unity_conflicts {
                content = content.child(div().pl(theme.spacing.sp_2).child(rich(
                    theme,
                    locales,
                    language,
                    "projects:manage:dialog:package not supported your unity",
                    &Values::new().var("pkg", display_name(pkg_id)),
                )));
            }
        }
        // The legacy removals, the kept missing packages and the unlocked
        // directories.
        if !confirm.changes.remove_legacy_files.is_empty()
            || !confirm.changes.remove_legacy_folders.is_empty()
        {
            content = content.child(
                div().text_color(theme.colors.destructive).child(
                    locales
                        .t(
                            language,
                            "projects:manage:dialog:files and directories are removed as legacy",
                            &Values::new(),
                        )
                        .into_owned(),
                ),
            );
            for file in confirm
                .changes
                .remove_legacy_files
                .iter()
                .chain(confirm.changes.remove_legacy_folders.iter())
            {
                content = content.child(div().pl(theme.spacing.sp_2).child(file.clone()));
            }
        }
        if !confirm.changes.skipped_missing.is_empty() {
            content = content.child(
                div().text_color(theme.colors.warning).child(
                    locales
                        .t(
                            language,
                            "projects:manage:dialog:installed missing packages are kept",
                            &Values::new(),
                        )
                        .into_owned(),
                ),
            );
            for (pkg_id, version) in &confirm.changes.skipped_missing {
                content = content.child(
                    div().pl(theme.spacing.sp_2).child(
                        locales
                            .t(
                                language,
                                "projects:manage:dialog:keep package",
                                &Values::new()
                                    .var("name", display_name(pkg_id))
                                    .var("version", version.clone()),
                            )
                            .into_owned(),
                    ),
                );
            }
        }
        let unlocked: Vec<String> = confirm
            .changes
            .conflicts
            .iter()
            .flat_map(|(_, conflict)| conflict.unlocked_names.iter().cloned())
            .collect();
        if !unlocked.is_empty() {
            content = content.child(
                div()
                    .text_color(theme.colors.destructive)
                    .child(
                        locales
                            .t(
                                language,
                                "projects:manage:dialog:packages installed in the following directories will be removed",
                                &Values::new(),
                            )
                            .into_owned(),
                    ),
            );
            for name in unlocked {
                content = content.child(div().pl(theme.spacing.sp_2).child(name));
            }
        }

        // The footer: cancel plus the delayed apply (the old
        // `DelayedButton`: destructive when the changes need care, warning
        // otherwise, holding 1000ms when a double check is needed).
        let accepts = confirm.accepts_clicks();
        let needs_care = confirm.breaking || confirm.incompatible;
        let apply_variant = if needs_care {
            ButtonVariant::Destructive
        } else {
            ButtonVariant::Warning
        };
        let apply = Button::new(
            "alcom-manage-apply",
            locales.t(language, "projects:manage:button:apply", &Values::new()),
        )
        .variant(apply_variant)
        .disabled(!accepts)
        .on_click(on_manage_click(&weak, |manage, cx| {
            manage.apply_confirmed(cx);
        }))
        .build(theme);
        let cancel = Button::new(
            "alcom-manage-confirm-cancel",
            locales.t(language, "general:button:cancel", &Values::new()),
        )
        .variant(ButtonVariant::Default)
        .on_click(on_manage_click(&weak, |manage, cx| {
            manage.cancel_operation(cx);
            cx.notify();
        }))
        .build(theme);
        content = content.child(
            div()
                .flex()
                .flex_row()
                .justify_end()
                .gap(theme.spacing.sp_2)
                .pt(theme.spacing.sp_2)
                .child(cancel)
                .child(apply),
        );
        if let Some(dialog) = Dialog::new(
            "alcom-manage-changes",
            locales.t(
                language,
                "projects:manage:dialog:confirm changes header",
                &Values::new(),
            ),
        )
        .open(true)
        .content(content)
        .build(theme)
        {
            dialogs.push(dialog);
        }
    }

    // The missing-dependencies dialog.
    if let Some(dependencies) = manage.missing_dependencies.clone() {
        let mut content = div().flex().flex_col().gap(theme.spacing.sp_2).child(rich(
            theme,
            locales,
            language,
            "projects:manage:dialog:missing dependencies description",
            &Values::new(),
        ));
        for (name, version) in dependencies {
            content = content.child(
                div()
                    .pl(theme.spacing.sp_2)
                    // the old list hardcodes "version" (no i18n key
                    // exists for it; the JSON5 files are byte-locked)
                    .child(format!("{name} version {version}")),
            );
        }
        let ok = Button::new(
            "alcom-manage-missing-close",
            locales.t(language, "general:button:close", &Values::new()),
        )
        .variant(ButtonVariant::Default)
        .on_click(on_manage_click(&weak, |manage, cx| {
            manage.missing_dependencies = None;
            cx.notify();
        }))
        .build(theme);
        content = content.child(
            div()
                .flex()
                .flex_row()
                .justify_end()
                .pt(theme.spacing.sp_2)
                .child(ok),
        );
        if let Some(dialog) = Dialog::new(
            "alcom-manage-missing",
            locales.t(
                language,
                "projects:manage:dialog:missing dependencies",
                &Values::new(),
            ),
        )
        .open(true)
        .content(content)
        .build(theme)
        {
            dialogs.push(dialog);
        }
    }

    // The show-prerelease confirmation.
    if classic && manage.prerelease_confirm {
        let content =
            div()
                .flex()
                .flex_col()
                .gap(theme.spacing.sp_2)
                .child(rich(
                    theme,
                    locales,
                    language,
                    "settings:dialog:show prerelease packages description",
                    &Values::new(),
                ))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .justify_end()
                        .gap(theme.spacing.sp_2)
                        .pt(theme.spacing.sp_2)
                        .child(
                            Button::new(
                                "alcom-manage-prerelease-cancel",
                                locales.t(language, "general:button:cancel", &Values::new()),
                            )
                            .variant(ButtonVariant::Default)
                            .on_click(on_manage_click(&weak, |manage, cx| {
                                manage.prerelease_confirm = false;
                                cx.notify();
                            }))
                            .build(theme),
                        )
                        .child(
                            Button::new(
                                "alcom-manage-prerelease-enable",
                                locales.t(
                                    language,
                                    "settings:dialog:enable show prerelease packages",
                                    &Values::new(),
                                ),
                            )
                            .variant(ButtonVariant::Warning)
                            .on_click(on_manage_click(&weak, move |manage, cx| {
                                manage.prerelease_confirm = false;
                                manage.set_show_prerelease(true);
                                let env = manage.env.clone();
                                cx.spawn(async move |view, cx| {
                                    let result = alcom_core::operations::settings::
                                    set_show_prerelease_packages(&env.io, &env.settings, true)
                                        .await;
                                    settle_filter_repositories(view, result, false, cx);
                                })
                                .detach();
                            }))
                            .build(theme),
                        ),
                );
        if let Some(dialog) = Dialog::new(
            "alcom-manage-prerelease",
            locales.t(
                language,
                "settings:dialog:show prerelease packages",
                &Values::new(),
            ),
        )
        .open(true)
        .content(content)
        .build(theme)
        {
            dialogs.push(dialog);
        }
    }

    // The Unity-version migration flow's dialogs (ticket #015). Each phase
    // renders the old dialog; the dialog phases offer the flow's choices and
    // the async phases stream their progress plus the cancel button. The
    // dependency phases render nothing here: `ConfirmDeps` is the old
    // silent `checkUnityDependencies` await, and `DependencyDialog` is the
    // fix-up dialog itself — a projects-view dialog rendered above the
    // manage screen (ticket #031).
    if classic
        && let Some(flow) = manage.migration.as_ref()
        && !matches!(
            flow.phase,
            MigrationPhase::ConfirmDeps { .. } | MigrationPhase::DependencyDialog
        )
    {
        // The choices a migration dialog's buttons make.
        enum MigrateAction {
            Backup(ProjectBackupType),
            Select(usize),
            Retry { rechecking: bool },
            Cancel,
        }
        // The right-aligned button row; `actions` are `(id, label, choice)`.
        fn button_row(
            theme: &Theme,
            weak: &gpui::WeakEntity<ProjectsView>,
            actions: Vec<(ElementId, String, MigrateAction)>,
        ) -> Div {
            let mut row = div()
                .flex()
                .flex_row()
                .justify_end()
                .gap(theme.spacing.sp_2)
                .pt(theme.spacing.sp_2);
            for (id, label, action) in actions {
                // The old `{rechecking && <LoaderCircle …/>}` with
                // `disabled={rechecking}`: the re-check button disables
                // and shows its spinner while the refresh runs.
                let rechecking = matches!(action, MigrateAction::Retry { rechecking: true });
                let button = Button::new(id, label)
                    .variant(ButtonVariant::Default)
                    .disabled(rechecking)
                    .on_click(on_manage_click(weak, move |manage, cx| match action {
                        MigrateAction::Backup(backup_type) => {
                            manage.migration_choose_backup_type(backup_type, cx)
                        }
                        MigrateAction::Select(index) => manage.migration_select_unity(index, cx),
                        MigrateAction::Retry { .. } => manage.migration_retry_find_unity(cx),
                        MigrateAction::Cancel => manage.cancel_migration(cx),
                    }));
                let button = if rechecking {
                    button.icon(recheck_spinner(theme))
                } else {
                    button
                };
                row = row.child(button.build(theme));
            }
            row
        }

        let target = flow.target_version.clone();
        let unity_major = crate::projects::listing::unity_major_name(&target);

        // The header key, the description body (if any) and the buttons.
        let header: &'static str;
        let body: Option<Div>;
        let actions: Vec<(ElementId, String, MigrateAction)>;
        match &flow.phase {
            MigrationPhase::ConfirmDeps { .. } | MigrationPhase::DependencyDialog => {
                unreachable!("the guard above skips the dependency phases")
            }
            MigrationPhase::UnityNotFound {
                rechecking,
                not_found,
                ..
            } => {
                header = migration_header_key(&flow.data);
                let mut dialog_body = div().child(rich(
                    theme,
                    locales,
                    language,
                    "projects:manage:dialog:exact version unity not found for patch migration description",
                    &Values::new()
                        .var("unity", target.clone())
                        .var("unityMajor", unity_major.clone()),
                ));
                if *not_found {
                    // The old `WarningMessage` below the description (the
                    // same pattern as the projects UnityInstall dialog).
                    dialog_body = dialog_body.child(warning_row(
                        theme,
                        locales,
                        language,
                        "projects:dialog:unity still not found",
                        &Values::new().var("unity", target.clone()),
                    ));
                }
                body = Some(dialog_body);
                // The old `NoExactUnity2022Dialog`: re-check the installed
                // Unity, or close (abort). The install-link "open unity hub"
                // button is deferred; the URL-open plumbing exists but is
                // not wired into this dialog yet.
                actions = vec![
                    (
                        "alcom-manage-migration-recheck".into(),
                        locales
                            .t(
                                language,
                                "general:button:check installation",
                                &Values::new(),
                            )
                            .into_owned(),
                        MigrateAction::Retry {
                            rechecking: *rechecking,
                        },
                    ),
                    (
                        "alcom-manage-migration-close".into(),
                        locales
                            .t(language, "general:button:close", &Values::new())
                            .into_owned(),
                        MigrateAction::Cancel,
                    ),
                ];
            }
            MigrationPhase::ConfirmBackup { dialog_kind } => {
                header = migration_header_key(&flow.data);
                // The description body. The patch and the VRC-supported
                // migration carry fixed copy; the version change picks its
                // category, with the VRChat supported/unsupported variant
                // falling back to the bare category when that key is absent
                // (the old `tc([vrchat, base])` array fallback — `t()`
                // returns the key on a miss, so an equal result means the
                // VRChat variant is missing).
                let description_key: String;
                let mut values = Values::new();
                match dialog_kind {
                    ConfirmDialogKind::Patch => {
                        description_key =
                            "projects:dialog:migrate unity2022 patch description".to_string();
                        values = values.var("unity", target.clone());
                    }
                    ConfirmDialogKind::Migration => {
                        description_key = "projects:dialog:vpm migrate description".to_string();
                    }
                    ConfirmDialogKind::VersionChange => {
                        if flow.data.kind == ChangeUnityKind::ChangeChina {
                            description_key =
                                "projects:manage:dialog:changing china releases".to_string();
                        } else {
                            let category = match flow.data.kind {
                                ChangeUnityKind::DowngradeMajor => "downgrade major",
                                ChangeUnityKind::DowngradePatchOrMinor => "downgrade minor",
                                ChangeUnityKind::UpgradePatchOrMinor => "upgrade minor",
                                ChangeUnityKind::UpgradeMajor => "upgrade major",
                                ChangeUnityKind::ChangeChina => unreachable!(),
                            };
                            let base = format!("projects:manage:dialog:{category}");
                            if flow.data.is_vrc {
                                let variant = if flow.data.is_target_version_supported_by_vrc {
                                    "supported"
                                } else {
                                    "unsupported"
                                };
                                let vrchat =
                                    format!("projects:manage:dialog:{category} vrchat {variant}");
                                let vrchat_missing =
                                    locales.t(language, &vrchat, &Values::new()) == vrchat.as_str();
                                description_key = if vrchat_missing { base } else { vrchat };
                            } else {
                                description_key = base;
                            }
                        }
                    }
                }
                body = Some(div().child(rich(theme, locales, language, &description_key, &values)));
                // Every confirmation dialog can be dismissed; the old
                // dialogs all lead with `general:button:cancel`.
                let cancel = (
                    "alcom-manage-migration-cancel".into(),
                    locales
                        .t(language, "general:button:cancel", &Values::new())
                        .into_owned(),
                    MigrateAction::Cancel,
                );
                let mut dialog_actions = vec![cancel];
                for &choice in confirm_dialog_backup_choices(*dialog_kind) {
                    let (label_key, id) = confirm_dialog_button(*dialog_kind, choice);
                    dialog_actions.push((
                        id.into(),
                        locales.t(language, label_key, &Values::new()).into_owned(),
                        MigrateAction::Backup(choice),
                    ));
                }
                actions = dialog_actions;
            }
            MigrationPhase::SelectUnity { installations } => {
                header = "projects:dialog:select unity header";
                let mut list = div().flex().flex_col().gap(theme.spacing.sp_2);
                for (_path, version, _hub) in installations {
                    list = list.child(div().child(version.clone()));
                }
                body = Some(list);
                // One button per installation (the old selector's rows),
                // led by the cancel the old selector offers.
                let mut select_actions: Vec<(ElementId, String, MigrateAction)> = vec![(
                    "alcom-manage-migration-cancel".into(),
                    locales
                        .t(language, "general:button:cancel", &Values::new())
                        .into_owned(),
                    MigrateAction::Cancel,
                )];
                select_actions.extend(installations.iter().enumerate().map(
                    |(index, (_path, version, _hub))| {
                        (
                            ElementId::Name(SharedString::from(format!(
                                "alcom-manage-migration-select-{index}"
                            ))),
                            version.clone(),
                            MigrateAction::Select(index),
                        )
                    },
                ));
                actions = select_actions;
            }
            MigrationPhase::Copying { progress, .. } => {
                header = migration_header_key(&flow.data);
                // The old `MigrationCopyingDialog`: the copy runs to
                // completion with no cancel (`dialog.ask`, not
                // `askClosing`); its body is the copying message, the
                // localized k/n line and the progress bar over the "do
                // not close" notice (`-unity-migration.tsx`).
                let content = div()
                    .flex()
                    .flex_col()
                    .gap(theme.spacing.sp_2)
                    .child(rich(
                        theme,
                        locales,
                        language,
                        "projects:pre-migrate copying...",
                        &Values::new(),
                    ))
                    .child(rich(
                        theme,
                        locales,
                        language,
                        "projects:dialog:proceed k/n",
                        &Values::new()
                            .var("count", progress.proceed as i64)
                            .var("total", progress.total as i64),
                    ))
                    .child(
                        Progress::new("alcom-manage-migration-copy-progress")
                            .value(progress.proceed as f64)
                            .max(progress.total as f64)
                            .build(theme),
                    )
                    .child(rich(
                        theme,
                        locales,
                        language,
                        "projects:do not close",
                        &Values::new(),
                    ));
                body = Some(content);
                actions = vec![];
            }
            MigrationPhase::BackingUp { progress, .. } => {
                header = migration_header_key(&flow.data);
                // The old `BackupProjectDialog` keeps a cancel; its body
                // is the creating-backup message, the localized k/n
                // line, the last-proceed line and the progress bar
                // (`BackupProjectDialog.tsx` — the standalone dialog
                // renders the same component).
                let content = div()
                    .flex()
                    .flex_col()
                    .gap(theme.spacing.sp_2)
                    .child(rich(
                        theme,
                        locales,
                        language,
                        "projects:dialog:creating backup of...",
                        &Values::new().var("name", name_from_path(&flow.project_path)),
                    ))
                    .child(rich(
                        theme,
                        locales,
                        language,
                        "projects:dialog:proceed k/n",
                        &Values::new()
                            .var("count", progress.proceed as i64)
                            .var("total", progress.total as i64),
                    ))
                    // The old `overflow-hidden w-full whitespace-pre`
                    // last-proceed line: one line, clipped when longer
                    // than the dialog (the standalone port's form).
                    .child(
                        div()
                            .w_full()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .child(progress.last_proceed_line().to_string()),
                    )
                    .child(
                        Progress::new("alcom-manage-migration-backup-progress")
                            .value(progress.proceed as f64)
                            .max(progress.total as f64)
                            .build(theme),
                    );
                body = Some(content);
                actions = vec![(
                    "alcom-manage-migration-cancel".into(),
                    locales
                        .t(language, "general:button:cancel", &Values::new())
                        .into_owned(),
                    MigrateAction::Cancel,
                )];
            }
            MigrationPhase::Migrating { .. } => {
                header = migration_header_key(&flow.data);
                body = Some(
                    div()
                        .flex()
                        .flex_col()
                        .gap(theme.spacing.sp_2)
                        .child(rich(
                            theme,
                            locales,
                            language,
                            "projects:migrating...",
                            &Values::new(),
                        ))
                        .child(rich(
                            theme,
                            locales,
                            language,
                            "projects:do not close",
                            &Values::new(),
                        )),
                );
                // The old `MigrationMigratingDialog` offers no cancel: the
                // SDK migration runs to completion (`dialog.replace`).
                actions = vec![];
            }
            MigrationPhase::CallingUnity { output, .. } => {
                header = migration_header_key(&flow.data);
                let mut lines = div().flex().flex_col().gap(theme.spacing.h_px);
                for line in output.lines() {
                    // The old dialog renders each line's bare text.
                    lines = lines.child(div().child(line.text.clone()));
                }
                body = Some(
                    div()
                        .flex()
                        .flex_col()
                        .gap(theme.spacing.sp_2)
                        .child(rich(
                            theme,
                            locales,
                            language,
                            "projects:manage:dialog:unity migrate finalizing...",
                            &Values::new().var("unityMajor", unity_major.clone()),
                        ))
                        .child(rich(
                            theme,
                            locales,
                            language,
                            "projects:do not close",
                            &Values::new(),
                        ))
                        .child(lines),
                );
                // The old dialog is `askClosing`: it can be dismissed
                // mid-run, so a cancel stays.
                actions = vec![(
                    "alcom-manage-migration-cancel".into(),
                    locales
                        .t(language, "general:button:cancel", &Values::new())
                        .into_owned(),
                    MigrateAction::Cancel,
                )];
            }
        }

        let mut content = div().flex().flex_col().gap(theme.spacing.sp_2);
        if let Some(body) = body {
            content = content.child(body);
        }
        content = content.child(button_row(theme, &weak, actions));
        if let Some(dialog) = Dialog::new(
            "alcom-manage-migration",
            locales.t(language, header, &Values::new()),
        )
        .open(true)
        .content(content)
        .build(theme)
        {
            dialogs.push(dialog);
        }
    }

    dialogs
}

/// The warning box (breaking changes / incompatibility).
fn warning_box(theme: &Theme, locales: &LocaleSet, language: Language, key: &str) -> Div {
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap(theme.spacing.sp_2)
        .mt(theme.spacing.sp_3)
        .py(px(8.0))
        .border(theme.spacing.h_px)
        .border_color(theme.colors.warning)
        .rounded(theme.radii.md)
        .child(icon(Icon::CircleAlert, theme.colors.warning, px(20.0)))
        .child(rich(theme, locales, language, key, &Values::new()))
}

/// The change row's i18n spec: the label key, its interpolated values and
/// whether the change is breaking.
fn change_row_spec(display: &PackageChangeDisplay) -> (&'static str, Values, bool) {
    let name = display.display_name.clone();
    let values = |version: &alcom_core::dto::TauriVersion| {
        Values::new()
            .var("name", name.clone())
            .var("version", to_version_string(version))
    };
    match &display.kind {
        ChangeKind::UpgradeMajor {
            version,
            previous_version,
            ..
        } => (
            "projects:manage:dialog:upgrade package",
            values(version).var("previousVersion", to_version_string(previous_version)),
            true,
        ),
        ChangeKind::Upgrade {
            version,
            previous_version,
            ..
        } => (
            "projects:manage:dialog:upgrade package",
            values(version).var("previousVersion", to_version_string(previous_version)),
            false,
        ),
        ChangeKind::Downgrade {
            version,
            previous_version,
            ..
        } => (
            "projects:manage:dialog:downgrade package",
            values(version).var("previousVersion", to_version_string(previous_version)),
            false,
        ),
        ChangeKind::InstallNew { version, .. } => (
            "projects:manage:dialog:install package",
            values(version),
            false,
        ),
        ChangeKind::Reinstall { version, .. } => (
            "projects:manage:dialog:reinstall package",
            values(version),
            false,
        ),
        ChangeKind::UninstallRequested => (
            "projects:manage:dialog:uninstall package as requested",
            Values::new().var("name", name.clone()),
            false,
        ),
        ChangeKind::UninstallUnused => (
            "projects:manage:dialog:uninstall package as unused",
            Values::new().var("name", name.clone()),
            false,
        ),
        ChangeKind::UninstallLegacy => (
            "projects:manage:dialog:uninstall package as legacy",
            Values::new().var("name", name.clone()),
            false,
        ),
    }
}

/// One categorized change row of the confirm dialog.
fn change_row(
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    display: &PackageChangeDisplay,
) -> Div {
    let (key, values, breaking) = change_row_spec(display);
    let mut row = div()
        .flex()
        .flex_col()
        .child(rich(theme, locales, language, key, &values));
    if breaking {
        row = row.child(
            div()
                .text_size(theme.typography.sm)
                .text_color(theme.colors.muted_foreground)
                .child(
                    locales
                        .t(
                            language,
                            "projects:manage:dialog:breaking changes",
                            &Values::new(),
                        )
                        .into_owned(),
                ),
        );
    }
    row
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::AppEnv;
    use crate::i18n::Value;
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
            view_mode: commands["environment_project_view_mode"]
                .as_str()
                .unwrap_or("List")
                .to_string(),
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
                    manage.upgrade_all_menu_below = None;
                    manage.reinstall_menu_below = None;
                    manage.filter_menu_below = None;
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
        ($cx:expr, $window:expr, $selector:expr, $field:ident) => {{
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
            assert_eq!(
                opened,
                Some(bounds),
                "the `{}` menu must anchor below its trigger's bounds, not at the pointer",
                $selector
            );
            reset_menus($cx, $window);
        }};
    }

    /// Finding F4: the five screen-level manage menus route through
    /// their triggers — the click records the trigger's probed
    /// window-space bounds (via [`MenuProbe`]) into the menu's
    /// open state, and [`ContextMenu::open_below`] anchors the panel
    /// below them instead of at the pointer.
    #[gpui::test]
    async fn manage_menus_route_trigger_bounds_not_pointer(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (env, _dir, _runtime) = test_env();
        let window = cx.add_window(|_, _| seeded_manage_view(env.clone()));
        cx.run_until_parked();
        let mut cx = VisualTestContext::from_window(*window, cx);

        // The header's Unity-version selector (a radix `Select`).
        assert_trigger_anchor!(&mut cx, &window, "manage-unity-trigger", unity_menu_below);
        // The open-unity chevron (a `DropdownMenu`).
        assert_trigger_anchor!(
            &mut cx,
            &window,
            "manage-project-chevron",
            project_menu_below
        );
        // The heading's reinstall-all ellipsis (a `DropdownMenu`).
        assert_trigger_anchor!(
            &mut cx,
            &window,
            "manage-reinstall-trigger",
            reinstall_menu_below
        );
        // The heading's package-filters button (a `DropdownMenu`).
        assert_trigger_anchor!(
            &mut cx,
            &window,
            "manage-filters-trigger",
            filter_menu_below
        );
        // The upgrade-all split's chevron (the `SplitButton`'s
        // `DropdownMenu`) — the fixture augmentation yields two actions.
        assert_trigger_anchor!(
            &mut cx,
            &window,
            "manage-upgrade-all-chevron",
            upgrade_all_menu_below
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

    #[test]
    fn change_row_spec_keys_and_values_match_the_old_dialog() {
        let display = |kind: ChangeKind| PackageChangeDisplay {
            package_id: "com.test.package".to_string(),
            display_name: "Test Package".to_string(),
            kind,
        };
        let version = || TauriVersion {
            major: 1,
            minor: 2,
            patch: 3,
            pre: String::new(),
            build: String::new(),
        };
        let previous = || TauriVersion {
            major: 0,
            minor: 9,
            patch: 0,
            pre: "rc.1".to_string(),
            build: "42".to_string(),
        };
        let text = |s: &str| Value::Text(s.to_string());

        // The upgrade family shares its key; only the major upgrade is
        // breaking, and both carry the previous version.
        let (key, values, breaking) = change_row_spec(&display(ChangeKind::UpgradeMajor {
            version: version(),
            previous_version: previous(),
        }));
        assert_eq!(key, "projects:manage:dialog:upgrade package");
        assert_eq!(values.get("name"), Some(&text("Test Package")));
        assert_eq!(values.get("version"), Some(&text("1.2.3")));
        assert_eq!(values.get("previousVersion"), Some(&text("0.9.0-rc.1+42")));
        assert!(breaking);

        let (key, values, breaking) = change_row_spec(&display(ChangeKind::Upgrade {
            version: version(),
            previous_version: previous(),
        }));
        assert_eq!(key, "projects:manage:dialog:upgrade package");
        assert_eq!(values.get("version"), Some(&text("1.2.3")));
        assert_eq!(values.get("previousVersion"), Some(&text("0.9.0-rc.1+42")));
        assert!(!breaking);

        let (key, values, breaking) = change_row_spec(&display(ChangeKind::Downgrade {
            version: version(),
            previous_version: previous(),
        }));
        assert_eq!(key, "projects:manage:dialog:downgrade package");
        assert_eq!(values.get("version"), Some(&text("1.2.3")));
        assert_eq!(values.get("previousVersion"), Some(&text("0.9.0-rc.1+42")));
        assert!(!breaking);

        let (key, values, breaking) =
            change_row_spec(&display(ChangeKind::InstallNew { version: version() }));
        assert_eq!(key, "projects:manage:dialog:install package");
        assert_eq!(values.get("name"), Some(&text("Test Package")));
        assert_eq!(values.get("version"), Some(&text("1.2.3")));
        assert!(!breaking);

        let (key, values, breaking) =
            change_row_spec(&display(ChangeKind::Reinstall { version: version() }));
        assert_eq!(key, "projects:manage:dialog:reinstall package");
        assert_eq!(values.get("name"), Some(&text("Test Package")));
        assert_eq!(values.get("version"), Some(&text("1.2.3")));
        assert!(!breaking);

        // The uninstall arms carry the name only — no version.
        for (kind, key) in [
            (
                ChangeKind::UninstallRequested,
                "projects:manage:dialog:uninstall package as requested",
            ),
            (
                ChangeKind::UninstallUnused,
                "projects:manage:dialog:uninstall package as unused",
            ),
            (
                ChangeKind::UninstallLegacy,
                "projects:manage:dialog:uninstall package as legacy",
            ),
        ] {
            let (got_key, values, breaking) = change_row_spec(&display(kind));
            assert_eq!(got_key, key);
            assert_eq!(values.get("name"), Some(&text("Test Package")));
            assert_eq!(values.get("version"), None);
            assert!(!breaking);
        }
    }
}
