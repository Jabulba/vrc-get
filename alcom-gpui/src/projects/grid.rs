/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! The projects grid view — the old UI's `-projects-grid-card.tsx` +
//! `-project-grid-item.tsx`: a sort bar card above a grid of project cards.
//!
//! The old grid is a CSS grid (`grid-cols-1 md:grid-cols-2 2xl:grid-cols-3`);
//! gpui's Taffy grid lays the items out the same way, so the column count is
//! the only thing derived from the window width. Every text box carries the
//! old UI's Tailwind line-height bundle (16/24, 14/20, 12/16) so the
//! content-driven item heights (178px, 198px for legacy types) match the
//! browser's.

use crate::i18n::{Language, LocaleSet, Values};
use crate::projects::icons::{Icon, svg_bytes};
use crate::projects::listing::{
    Sorting, SortingKey, day_string, format_date_offset, is_legacy_type, project_type_kind,
};
use crate::projects::row_actions;
use crate::projects::table;
use crate::projects::unity::UnityStatusInfo;
use crate::projects_view::ProjectsView;
use crate::theme::Theme;
use crate::view_actions::on_view_open_change;
use crate::widgets::button::{Button, ButtonIcon, ButtonSize, ButtonVariant};
use crate::widgets::form::{Card, Select};
use alcom_core::operations::projects::TauriProject;
use gpui::{
    Context, Div, FocusHandle, InteractiveElement, ParentElement, SharedString, Styled, Window,
    div, px,
};
use std::collections::HashMap;
use std::time::Instant;

/// The grid select's options in the old `sortingOptions` order: the sorting
/// key each option selects and its label key. One table, so a new sort key
/// is a single edit here and in `SortingKey`. `pub(crate)`: the view sizes
/// its per-option focus-handle pool from the length.
pub(crate) const GRID_SORT_OPTIONS: [(SortingKey, &str); 5] = [
    (SortingKey::Name, "general:name"),
    (SortingKey::Type, "projects:type"),
    (SortingKey::Unity, "projects:unity"),
    (SortingKey::CreatedAt, "general:created at"),
    (SortingKey::LastModified, "general:last modified"),
];

/// The projects grid: the sort bar card and the item grid.
// The wide signature is the render contract: every parameter is an
// orthogonal input the grid needs; bundling them would relocate the same
// references, not remove them.
#[allow(clippy::too_many_arguments)]
pub fn grid(
    window: &mut Window,
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    projects: &[&TauriProject],
    sorting: Sorting,
    now_ms: i64,
    loading: bool,
    statuses: &HashMap<String, UnityStatusInfo>,
    guard_map: &HashMap<String, Instant>,
    select_handles: &[FocusHandle],
    sort_menu_open: bool,
    cx: &mut Context<ProjectsView>,
) -> Div {
    let spacing = &theme.spacing;
    let colors = &theme.colors;

    // The sort bar: `Sort by:` label, the key select, the order arrow.
    let selected = GRID_SORT_OPTIONS
        .iter()
        .position(|(key, _)| *key == sorting.key())
        .unwrap_or(0);
    let sort_by: SharedString = locales
        .t(language, "projects:sort by", &Values::new())
        .into_owned()
        .into();
    let label = div()
        .text_size(theme.typography.base)
        .line_height(px(20.0))
        .whitespace_nowrap()
        .pl(spacing.sp_2)
        .child(sort_by);

    let options: Vec<SharedString> = GRID_SORT_OPTIONS
        .iter()
        .map(|(_, key)| locales.t(language, key, &Values::new()).into_owned().into())
        .collect();
    let weak = cx.entity().downgrade();
    let weak_sort = cx.entity().downgrade();
    let select = Select::new(
        "alcom-projects-grid-sorting",
        options,
        selected,
        select_handles,
    )
    .on_change(move |index, _window, app| {
        if let Some(&(key, _)) = GRID_SORT_OPTIONS.get(index)
            && let Some(view) = weak.upgrade()
        {
            view.update(app, |view, cx| view.set_grid_sorting_key(key, cx));
        }
    })
    // The single-open coordinator (the old radix menus dismiss each
    // other): the sort menu's open state routes through the screen.
    .open(sort_menu_open)
    .on_open_change(on_view_open_change(&weak_sort, |open, view, cx| {
        view.set_grid_sort_menu_open(open, cx)
    }))
    .build(theme)
    // The old trigger is `w-40` with the select base's `min-w-200`;
    // the minimum is what binds, so the trigger renders at 200px.
    .w(spacing.select_trigger_min_w);

    let arrow = Button::icon_only("alcom-projects-grid-sort-order")
        .variant(ButtonVariant::Ghost)
        .size(ButtonSize::Icon)
        .icon(ButtonIcon::new(
            svg_bytes(
                if sorting.reversed() {
                    Icon::ArrowUp
                } else {
                    Icon::ArrowDown
                },
                colors.accent_foreground,
            ),
            px(16.0),
            colors.accent_foreground,
        ))
        .on_click(cx.listener(|this, _event, _window, cx| this.toggle_grid_order(cx)))
        .build(theme);

    // The old sort card: `flex items-center mb-3 flex-wrap p-2 gap-2
    // compact:p-1 compact:gap-1` (-projects-grid-card.tsx:90).
    let sort_card = Card::new()
        .padding(if theme.compact {
            spacing.sp_1
        } else {
            spacing.sp_2
        })
        .child(label)
        .child(select)
        .child(arrow)
        .build(theme)
        .flex()
        .flex_row()
        .items_center()
        .flex_wrap()
        .gap(if theme.compact {
            spacing.sp_1
        } else {
            spacing.sp_2
        })
        .mb(spacing.sp_3);

    // The old area is a `ScrollArea`; the capture's content fits, so it only
    // clips — real scrolling is a later ticket. The old grid:
    // `grid-cols-1 md:grid-cols-2 2xl:grid-cols-3 gap-3 …
    // compact:grid-cols-2 compact:lg:grid-cols-3 compact:2xl:grid-cols-4
    // compact:gap-1.5` (-projects-grid-card.tsx:126-128).
    let width = window.bounds().size.width;
    let (columns, grid_gap) = if theme.compact {
        if width >= px(1536.0) {
            (4, spacing.sp_1_5)
        } else if width >= px(1024.0) {
            (3, spacing.sp_1_5)
        } else {
            (2, spacing.sp_1_5)
        }
    } else if width >= px(1536.0) {
        (3, spacing.sp_3)
    } else if width >= px(768.0) {
        (2, spacing.sp_3)
    } else {
        (1, spacing.sp_3)
    };
    // No `w_full`: the old `mr-4` shrinks the used width of a block grid
    // container (1218 - 16), so the columns measure 595 rather than 603.
    let mut grid_div = div()
        .grid()
        .grid_cols(columns)
        .gap(grid_gap)
        .mr(spacing.sp_4)
        .overflow_x_hidden();
    for project in projects {
        // The old guard is per-button: one row's Open Unity click only
        // disables that row's buttons.
        let guard = guard_map
            .get(project.path())
            .is_some_and(|until| Instant::now() < *until);
        grid_div = grid_div.child(grid_item(
            theme, locales, language, project, now_ms, loading, statuses, guard, cx,
        ));
    }
    let area = div().flex_1().w_full().overflow_hidden().child(grid_div);

    div()
        .flex()
        .flex_col()
        .h_full()
        .w_full()
        .overflow_hidden()
        .child(sort_card)
        .child(area)
}

/// One grid item card: the absolutely placed controls, the name block, the
/// type row, the dates row, and the button row. The old item carries no
/// opacity for removed/invalid/loading projects — only its controls disable.
#[allow(clippy::too_many_arguments)]
fn grid_item(
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    project: &TauriProject,
    now_ms: i64,
    loading: bool,
    statuses: &HashMap<String, UnityStatusInfo>,
    guard: bool,
    cx: &mut Context<ProjectsView>,
) -> Div {
    let colors = &theme.colors;
    let spacing = &theme.spacing;
    let path = project.path().to_string();
    let removed = !project.is_exists();
    let faded = removed || !project.is_valid();

    // The old `absolute top-2 right-2 gap-2 flex` controls: the favorite
    // star in its relative wrapper, then the ghost ellipsis trigger.
    let controls = div()
        .absolute()
        .top(spacing.sp_2)
        .right(spacing.sp_2)
        .flex()
        .gap(spacing.sp_2)
        .child(
            div()
                .relative()
                .flex()
                .items_center()
                .child(row_actions::favorite_star(
                    theme,
                    &path,
                    project.favorite(),
                    removed || loading,
                    cx,
                )),
        )
        .child(row_actions::grid_menu_ellipsis(theme, &path, cx));

    // The name block: display name (or name) over the path, both ellipsized.
    let name = project.display_name().unwrap_or(project.name()).to_string();
    let mut name_block = div().w_full().flex().flex_col().child(
        div()
            .text_size(theme.typography.base)
            .line_height(theme.typography.line_base())
            .whitespace_nowrap()
            .overflow_hidden()
            .text_ellipsis()
            .child(name),
    );
    if !theme.compact {
        // The old path `<p>` is `compact:hidden`
        // (-project-grid-item.tsx:147).
        name_block = name_block.child(
            div()
                .text_size(theme.typography.sm)
                .line_height(theme.typography.line_sm())
                .opacity(0.5)
                .whitespace_nowrap()
                .overflow_hidden()
                .text_ellipsis()
                .child(path.clone()),
        );
    }

    // The type row: the 20px kind icon, the display type (with the
    // destructive "Legacy" line under legacy types), the middot, the Unity
    // version.
    let kind = project_type_kind(&project.project_type());
    let type_row = div()
        .flex()
        .flex_row()
        .gap(spacing.sp_2)
        .child(
            div()
                .flex()
                .items_center()
                .child(table::type_icon(theme, kind)),
        )
        .child(table::type_stack(
            theme,
            locales,
            language,
            kind,
            is_legacy_type(&project.project_type()),
            Some((theme.typography.line_base(), theme.typography.line_sm())),
        ))
        .child(
            div()
                .text_size(theme.typography.sm)
                .line_height(theme.typography.line_sm())
                .flex()
                .flex_col()
                .justify_center()
                .child("·"),
        )
        .child(
            div().flex().flex_col().justify_center().child(
                div()
                    .text_size(theme.typography.sm)
                    .line_height(theme.typography.line_sm())
                    .child(project.unity().to_string()),
            ),
        );

    // The dates row: `Added: {day}` / `Last Modified: {offset}`, 12px muted.
    let created_label = locales
        .t(language, "general:created at", &Values::new())
        .into_owned();
    let modified_label = locales
        .t(language, "general:last modified", &Values::new())
        .into_owned();
    let (offset_key, offset_count) = format_date_offset(project.last_modified(), now_ms);
    let offset = locales
        .t(language, offset_key, &Values::new().count(offset_count))
        .into_owned();
    let dates = div()
        .flex()
        .flex_row()
        .gap(spacing.sp_1)
        .text_size(theme.typography.xs)
        .line_height(theme.typography.line_xs())
        .text_color(colors.muted_foreground)
        .child(div().child(format!(
            "{created_label}: {}",
            day_string(project.created_at())
        )))
        .child(div().child("/"))
        .child(div().child(format!("{modified_label}: {offset}")));

    // The button row: Open Unity (natural width here — no sizer), manage or
    // migrate, backup; the old wrapper adds `mt-2` on top of the flex gap.
    let buttons = div()
        .mt(spacing.sp_2)
        .flex()
        .flex_row()
        .flex_wrap()
        // The old `compact:gap-1` (-project-grid-item.tsx:230).
        .gap(if theme.compact {
            spacing.sp_1
        } else {
            spacing.sp_2
        })
        .justify_end()
        .child(row_actions::open_unity_button(
            theme,
            locales,
            language,
            project,
            statuses.get(path.as_str()),
            guard,
            loading,
            false,
            false,
            false,
            None,
            cx,
        ))
        .child(row_actions::manage_or_migrate_button(
            theme, locales, language, project, loading, cx,
        ))
        .child(row_actions::backup_button(
            theme,
            locales,
            language,
            &path,
            faded || loading,
            cx,
        ));

    let card = Card::new().padding(spacing.sp_3).build(theme);
    // The old card: `p-3 ... gap-2 ... compact:p-2 compact:pl-3
    // compact:gap-1` (-project-grid-item.tsx:72) — 8px on three sides,
    // 12px left, under compact.
    let card = if theme.compact {
        card.pt(spacing.sp_2)
            .pr(spacing.sp_2)
            .pb(spacing.sp_2)
            .pl(spacing.sp_3)
    } else {
        card
    };
    card.relative()
        .flex()
        .flex_col()
        .gap(if theme.compact {
            spacing.sp_1
        } else {
            spacing.sp_2
        })
        .group(row_actions::ROW_GROUP)
        .child(controls)
        .child(name_block)
        .child(type_row)
        .child(dates)
        .child(buttons)
}
