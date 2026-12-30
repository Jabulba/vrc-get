/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! The projects table — the old UI's `ScrollableCardTable` +
//! `-projects-list-card.tsx` + `-project-row.tsx`: a card with the sortable
//! header row and one row per project.
//!
//! The old table is a real `<table>` with `table-auto` sizing: every column
//! takes its max content, and the leftover width of the full-width table
//! goes to the columns that no row cell pins with `w-1`. With project rows,
//! every column but the name (max-w-64, no specified width) is pinned, so
//! the name absorbs the leftover; with only the header and the width
//! sizer's bare cells, all columns spread the leftover in proportion to
//! their maxes. The Open Unity button's column is pinned either way by the
//! invisible width-sizer row measuring all four of its labels. There is no
//! table element here, so this module computes those max-content widths
//! itself (with the window's text system) and lays the rows out as flex
//! rows. The sizer row itself is not rendered.

use crate::i18n::{Language, LocaleSet, Values};
use crate::projects::icons::{Icon, svg_bytes};
use crate::projects::listing::{
    ProjectTypeKind, Sorting, SortingKey, day_string, display_type_key, format_date_offset,
    is_legacy_type, project_type_kind,
};
use crate::projects::unity::UnityStatusInfo;
use crate::projects::{row_actions, row_actions::favorite_star};
use crate::projects_view::ProjectsView;
use crate::theme::Theme;
use crate::widgets::form::Card;
use alcom_core::operations::projects::TauriProject;
use gpui::prelude::*;
use gpui::{
    Context, Div, FontWeight, ParentElement, Pixels, Styled, TextRun, Window, div, px, svg,
};
use std::collections::HashMap;
use std::time::Instant;

/// The `<small>` label of a sortable header: `0.8em` of the 16px base,
/// normal weight, `leading-none`.
fn header_label_size(theme: &Theme) -> Pixels {
    px(theme.typography.base.as_f32() * 0.8)
}

/// The max-content width of `text` at `size` in `weight`, measured with the
/// window's text system.
pub(crate) fn measure(window: &Window, text: &str, size: Pixels, weight: FontWeight) -> Pixels {
    let runs = [TextRun {
        len: text.len(),
        font: gpui::Font {
            weight,
            ..Default::default()
        },
        color: Default::default(),
        background_color: None,
        underline: None,
        strikethrough: None,
    }];
    window
        .text_system()
        .layout_line(text, size, &runs, None)
        .width
}

/// The max-content width of every column of the table, in the old
/// `table-auto` sizing: the flex basis of each column. The share columns
/// grow with the same weights, so a table wider than the sum of the maxes
/// distributes the leftover in proportion to the maxes, like the old
/// `table-auto` distribution; the buttons column stays pinned.
#[derive(Clone, Copy)]
struct ColumnWidths {
    star: Pixels,
    name: Pixels,
    kind: Pixels,
    unity: Pixels,
    added: Pixels,
    last_modified: Pixels,
    buttons: Pixels,
}

/// The Open Unity button's four labels — the width sizer's stack.
const OPEN_UNITY_LABEL_KEYS: [&str; 4] = [
    "projects:button:open unity",
    "projects:button:bring unity to front",
    "projects:button:unity is open",
    "projects:button:opening unity",
];

fn compute_widths(
    window: &Window,
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    projects: &[&TauriProject],
    now_ms: i64,
) -> ColumnWidths {
    let spacing = &theme.spacing;
    let sm = theme.typography.sm;
    let base = theme.typography.base;
    let label = header_label_size(theme);
    let medium = FontWeight::MEDIUM;
    let t = |key: &'static str| locales.t(language, key, &Values::new()).into_owned();

    // The padding every cell carries (`px-2.5`, 10px each side) and the
    // header's own content (the 12px sort chevron next to the label).
    let cell_padding = spacing.sp_2_5.as_f32() * 2.0;
    let header_icon = spacing.sp_3.as_f32();

    let mut kind_cell = 0.0f32;
    let mut unity_cell = 0.0f32;
    let mut added_cell = 0.0f32;
    let mut last_modified_cell = 0.0f32;
    let mut name_cell = 0.0f32;
    let mut open_unity_w = 0.0f32;
    for project in projects {
        let kind = project_type_kind(&project.project_type());
        let mut kind_w = measure(window, &t(display_type_key(kind)), base, FontWeight::NORMAL);
        if is_legacy_type(&project.project_type()) {
            kind_w = kind_w.max(measure(
                window,
                &t("projects:type:legacy"),
                sm,
                FontWeight::NORMAL,
            ));
        }
        kind_cell = kind_cell.max(kind_w.as_f32());
        unity_cell =
            unity_cell.max(measure(window, project.unity(), base, FontWeight::NORMAL).as_f32());
        added_cell = added_cell.max(
            measure(
                window,
                &day_string(project.created_at()),
                base,
                FontWeight::NORMAL,
            )
            .as_f32(),
        );
        let (offset_key, offset_count) = format_date_offset(project.last_modified(), now_ms);
        let offset = locales
            .t(language, offset_key, &Values::new().count(offset_count))
            .into_owned();
        last_modified_cell =
            last_modified_cell.max(measure(window, &offset, base, FontWeight::NORMAL).as_f32());
        let mut name_w = measure(
            window,
            project.display_name().unwrap_or(project.name()),
            base,
            FontWeight::NORMAL,
        )
        .as_f32();
        if !theme.compact {
            // The old path `<p>` is `compact:hidden`, so compact rows do not
            // widen the name column.
            name_w = name_w.max(measure(window, project.path(), sm, FontWeight::NORMAL).as_f32());
        }
        name_cell = name_cell.max(name_w);
    }
    // The sizer row carries the Open Unity stack even when the table has
    // no project rows, so its four labels size the buttons column too.
    for key in OPEN_UNITY_LABEL_KEYS {
        open_unity_w =
            open_unity_w.max(measure(window, &t(key).to_uppercase(), sm, medium).as_f32());
    }
    // The row buttons size their column from their rendered (kit-uppercased)
    // boxes: `px-4` horizontal padding around the label. The old table's
    // width-sizer row carries the Manage button only — Migrate rows let the
    // flexible Open Unity button shrink instead of widening the column.
    let button_padding = spacing.sp_4.as_f32() * 2.0;
    let manage_w = measure(
        window,
        &t("projects:button:manage").to_uppercase(),
        sm,
        medium,
    )
    .as_f32()
        + button_padding;
    let backup_w =
        measure(window, &t("projects:backup").to_uppercase(), sm, medium).as_f32() + button_padding;

    // The buttons column: sizer basis + manage + backup + the 36px ellipsis
    // trigger, three 8px gaps, and the cell padding. The sizer's open-unity
    // button is text-only (`px-4` = 32px of padding).
    let open_unity_min = open_unity_w + spacing.sp_4.as_f32() * 2.0;
    let buttons = open_unity_min
        + manage_w
        + backup_w
        + spacing.h_9.as_f32()
        + spacing.sp_2.as_f32() * 3.0
        + cell_padding;

    // One sizing basis for all five header labels: padding + icon + label.
    let header_width = |key: &'static str| {
        cell_padding + header_icon + measure(window, &t(key), label, FontWeight::NORMAL).as_f32()
    };
    let kind_floor = cell_padding + spacing.sp_5.as_f32() + spacing.sp_2.as_f32() + kind_cell;

    ColumnWidths {
        star: px(cell_padding + spacing.sp_4.as_f32()),
        name: px(header_width("general:name").max(cell_padding + name_cell)),
        kind: px(header_width("projects:type").max(kind_floor)),
        unity: px(header_width("projects:unity").max(cell_padding + unity_cell)),
        added: px(header_width("general:created at").max(cell_padding + added_cell)),
        last_modified: px(
            header_width("general:last modified").max(cell_padding + last_modified_cell)
        ),
        buttons: px(buttons),
    }
}

/// The type icon of a project: avatars get the user round, worlds the globe,
/// everything else the help circle — 20px, outside any button (no size
/// override applies there).
pub(crate) fn type_icon(theme: &Theme, kind: ProjectTypeKind) -> Div {
    let icon = match kind {
        ProjectTypeKind::Avatars => Icon::CircleUserRound,
        ProjectTypeKind::Worlds => Icon::Globe,
        ProjectTypeKind::Sdk2 | ProjectTypeKind::Unknown => Icon::CircleHelp,
    };
    div().w(theme.spacing.sp_5).h(theme.spacing.sp_5).child(
        svg()
            .data(&svg_bytes(icon, theme.colors.card_foreground))
            .text_color(theme.colors.card_foreground)
            .w_full()
            .h_full(),
    )
}

/// The type stack shared by the table and grid rows: the display type,
/// with the destructive "Legacy" line under legacy types. The grid pins
/// line heights (its cards are content-driven); the table lets them
/// inherit, so it passes `None`.
pub(crate) fn type_stack(
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    kind: ProjectTypeKind,
    legacy: bool,
    line_heights: Option<(Pixels, Pixels)>,
) -> Div {
    let display_type = locales
        .t(language, display_type_key(kind), &Values::new())
        .into_owned();
    let mut display = div().text_size(theme.typography.base);
    let mut legacy_line = div()
        .text_size(theme.typography.sm)
        .text_color(theme.colors.destructive)
        .opacity(if theme.is_dark { 0.8 } else { 0.5 });
    if let Some((base_line_height, sm_line_height)) = line_heights {
        display = display.line_height(base_line_height);
        legacy_line = legacy_line.line_height(sm_line_height);
    }
    let mut stack = div()
        .flex()
        .flex_col()
        .justify_center()
        .child(display.child(display_type));
    if legacy {
        let legacy_label = locales
            .t(language, "projects:type:legacy", &Values::new())
            .into_owned();
        stack = stack.child(legacy_line.child(legacy_label));
    }
    stack
}

/// How a column takes its width in the flex row: `Fixed` pins the column to
/// its max content; `Share` takes the max content as the flex basis and
/// grows with the same weight, so the flexbox hands the table's leftover
/// width to the share columns in proportion to their maxes — the old
/// `table-auto` surplus distribution while no row cell pins the column;
/// `Flex` absorbs all the leftover (the name column once the rows pin
/// theirs with `w-1`).
pub(crate) enum ColumnBox {
    Fixed(Pixels),
    Share(Pixels),
    Flex,
}

impl ColumnBox {
    /// Sizes a cell div — a header cell or a row cell — for the column.
    pub(crate) fn apply(self, cell: Div) -> Div {
        match self {
            ColumnBox::Fixed(width) => cell.w(width),
            ColumnBox::Share(width) => cell.flex_basis(width).flex_grow(width.as_f32()),
            ColumnBox::Flex => cell.flex_1(),
        }
    }
}

/// The shared header-cell geometry: `p-2.5` with the primary bottom border
/// and the active/inactive background pair.
fn header_base(theme: &Theme, column: ColumnBox, active: bool) -> Div {
    let colors = &theme.colors;
    let spacing = &theme.spacing;
    // 37px: the old cell's `p-2.5` (20px) + 16px content + 1px border.
    let mut cell = column.apply(div().h(px(37.0)));
    cell = cell
        .p(spacing.sp_2_5)
        .border_b(spacing.h_px)
        .border_color(colors.primary)
        .flex()
        .items_center()
        .text_size(theme.typography.base);
    if active {
        cell = cell
            .bg(colors.primary)
            .text_color(colors.primary_foreground);
    } else {
        cell = cell
            .bg(colors.secondary)
            .text_color(colors.secondary_foreground);
    }
    cell
}

/// A sortable header cell: the 12px sort chevron (`icon_state`: the icon
/// and whether it is invisible — the "other" state keeps the double chevron
/// hidden but in place) next to the `<small>` label; clicking toggles the
/// sorting through the view.
fn sort_header_cell(
    theme: &Theme,
    column: ColumnBox,
    icon_state: (Icon, bool),
    label: String,
    sort_key: SortingKey,
    cx: &mut Context<ProjectsView>,
) -> Div {
    let spacing = &theme.spacing;
    let colors = &theme.colors;
    let active = icon_state.0 != Icon::ChevronsUpDown;

    let icon_color = if active {
        colors.primary_foreground
    } else {
        colors.secondary_foreground
    };
    let mut icon_div = div().w(spacing.sp_3).h(spacing.sp_3).child(
        svg()
            .data(&svg_bytes(icon_state.0, icon_color))
            .text_color(icon_color)
            .w_full()
            .h_full(),
    );
    if icon_state.1 {
        icon_div = icon_div.opacity(0.0);
    }

    header_base(theme, column, active).child(
        div()
            .flex()
            .w_full()
            .items_center()
            .cursor_pointer()
            .id(sort_key.as_config())
            .on_click(cx.listener(move |this, _event, _window, cx| {
                this.set_sorting_key(sort_key, cx);
            }))
            .child(icon_div)
            .child(
                div()
                    .text_size(header_label_size(theme))
                    .font_weight(FontWeight::NORMAL)
                    .child(label),
            ),
    )
}

/// The projects table: the card, the header row, and the project rows.
// The wide signature is the render contract: every parameter is an
// orthogonal input the table needs; bundling them would relocate the same
// references, not remove them.
#[allow(clippy::too_many_arguments)]
pub fn table(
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
    cx: &mut Context<ProjectsView>,
) -> Div {
    let colors = &theme.colors;
    let spacing = &theme.spacing;
    let widths = compute_widths(window, theme, locales, language, projects, now_ms);
    // With no project rows the old table's only body row is the width
    // sizer's bare cells: no column but the buttons is pinned, so the
    // leftover spreads over the columns in proportion to their maxes. With
    // rows, every non-name column carries a `w-1` cell and pins; the name
    // (max-w-64, no specified width) absorbs the leftover.
    let empty = projects.is_empty();
    let col_box = |w: Pixels| {
        if empty {
            ColumnBox::Share(w)
        } else {
            ColumnBox::Fixed(w)
        }
    };

    let t = |key: &'static str| locales.t(language, key, &Values::new()).into_owned();

    // The star header cell: the 16px star, no sorting.
    let star_header = header_base(theme, col_box(widths.star), false).child(
        div().w(spacing.sp_4).h(spacing.sp_4).child(
            // gpui paints an svg only when its own style carries a text
            // color (the tint it remaps the rendered alpha to); the sort
            // icons set it explicitly for the same reason.
            svg()
                .data(&svg_bytes(Icon::Star, colors.secondary_foreground))
                .text_color(colors.secondary_foreground)
                .w_full()
                .h_full(),
        ),
    );

    let reversed = sorting.reversed();
    let icon_for = |key: SortingKey| -> (Icon, bool) {
        if sorting.key() != key {
            (Icon::ChevronsUpDown, true)
        } else if reversed {
            (Icon::ChevronUp, false)
        } else {
            (Icon::ChevronDown, false)
        }
    };

    let header = div().flex().flex_row().w_full().child(star_header);
    let header = header
        .child(sort_header_cell(
            theme,
            // The name header shares the column only while no row pins it.
            if empty {
                ColumnBox::Share(widths.name)
            } else {
                ColumnBox::Flex
            },
            icon_for(SortingKey::Name),
            t("general:name"),
            SortingKey::Name,
            cx,
        ))
        .child(sort_header_cell(
            theme,
            col_box(widths.kind),
            icon_for(SortingKey::Type),
            t("projects:type"),
            SortingKey::Type,
            cx,
        ))
        .child(sort_header_cell(
            theme,
            col_box(widths.unity),
            icon_for(SortingKey::Unity),
            t("projects:unity"),
            SortingKey::Unity,
            cx,
        ))
        .child(sort_header_cell(
            theme,
            col_box(widths.added),
            icon_for(SortingKey::CreatedAt),
            t("general:created at"),
            SortingKey::CreatedAt,
            cx,
        ))
        .child(sort_header_cell(
            theme,
            col_box(widths.last_modified),
            icon_for(SortingKey::LastModified),
            t("general:last modified"),
            SortingKey::LastModified,
            cx,
        ));

    // The buttons column header: empty, secondary background.
    let header = header.child(header_base(theme, ColumnBox::Fixed(widths.buttons), false));

    let mut rows = div().flex().flex_col().w_full().child(header);
    for (idx, project) in projects.iter().enumerate() {
        // The old guard is per-button: one row's Open Unity click only
        // disables that row's buttons.
        let guard = guard_map
            .get(project.path())
            .is_some_and(|until| Instant::now() < *until);
        rows = rows.child(project_row(
            theme, locales, language, &widths, idx, project, now_ms, loading, statuses, guard, cx,
        ));
    }

    // The old card scrolls (`ScrollArea`); the capture's content fits, so the
    // card only needs to clip — real scrolling is a later ticket.
    Card::new()
        .build(theme)
        .overflow_hidden()
        .h_full()
        .w_full()
        .child(rows)
}

/// One project row: the seven cells, the old row's zebra background
/// (`even:bg-secondary/30` — the invisible sizer row makes the 0-based even
/// data indices the backgrounded ones) and the 50% opacity for
/// removed/invalid/loading projects.
// The wide signature is the render contract: every parameter is an
// orthogonal input the row needs; bundling them would relocate the same
// references, not remove them.
#[allow(clippy::too_many_arguments)]
fn project_row(
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    widths: &ColumnWidths,
    idx: usize,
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
    let invalid = !project.is_valid();
    let faded = removed || invalid || loading;

    let legacy = is_legacy_type(&project.project_type());
    let mut row = div()
        .flex()
        .flex_row()
        .w_full()
        // The old table rows: 60px, 68px when the legacy type adds its
        // line. Compact (cells `compact:py-1` -project-row.tsx:94 + the
        // kit's `compact:h-8` action buttons): the action cell drives
        // 40px (32 + 4×2); a legacy type stacks its line on the type
        // cell to 52px (24 + 20 + 4×2).
        .h(px(if theme.compact {
            if legacy { 52.0 } else { 40.0 }
        } else if legacy {
            68.0
        } else {
            60.0
        }))
        .items_center()
        .group(row_actions::ROW_GROUP);
    if idx.is_multiple_of(2) {
        row = row.bg(colors.secondary.opacity(0.3));
    }
    if faded {
        row = row.opacity(0.5);
    }

    // The favorite star cell.
    row = row.child(
        div()
            .w(widths.star)
            .px(spacing.sp_2_5)
            .flex()
            .items_center()
            .child(favorite_star(
                theme,
                &path,
                project.favorite(),
                removed || loading,
                cx,
            )),
    );

    // The name column: display name (or name) over the path.
    let name = project.display_name().unwrap_or(project.name()).to_string();
    let mut name_cell = div()
        .flex_1()
        .min_w(px(0.0))
        .px(spacing.sp_2_5)
        .overflow_hidden()
        .flex()
        .flex_col()
        .child(
            div()
                .text_size(theme.typography.base)
                .whitespace_nowrap()
                .child(name),
        );
    if !theme.compact {
        // The old path `<p>` is `compact:hidden` (-project-row.tsx:152).
        name_cell = name_cell.child(
            div()
                .text_size(theme.typography.sm)
                .opacity(0.5)
                .whitespace_nowrap()
                .child(path.clone()),
        );
    }
    row = row.child(name_cell);

    // The type column: the 20px kind icon plus the display type, with the
    // destructive "Legacy" line under legacy types.
    let kind = project_type_kind(&project.project_type());
    row = row.child(
        div()
            .w(widths.kind)
            .px(spacing.sp_2_5)
            .flex()
            .child(type_icon(theme, kind))
            .child(type_stack(theme, locales, language, kind, legacy, None)),
    );

    // Unity / added / last-modified columns.
    let (offset_key, offset_count) = format_date_offset(project.last_modified(), now_ms);
    let offset = locales
        .t(language, offset_key, &Values::new().count(offset_count))
        .into_owned();
    let added = day_string(project.created_at());
    row = row
        .child(
            div()
                .w(widths.unity)
                .px(spacing.sp_2_5)
                .flex()
                .items_center()
                .child(
                    div()
                        .text_size(theme.typography.base)
                        .child(project.unity().to_string()),
                ),
        )
        .child(
            div()
                .w(widths.added)
                .px(spacing.sp_2_5)
                .flex()
                .items_center()
                .child(div().text_size(theme.typography.base).child(added)),
        )
        .child(
            div()
                .w(widths.last_modified)
                .px(spacing.sp_2_5)
                .flex()
                .items_center()
                .child(div().text_size(theme.typography.base).child(offset)),
        );

    // The buttons column: Open Unity (flex-1 — it shrinks when a wider
    // sibling like Migrate appears), Manage/Migrate, Backup, and the
    // ellipsis menu trigger.
    let invalid_button = removed || invalid;
    row = row.child(
        div()
            .w(widths.buttons)
            .px(spacing.sp_2_5)
            .flex()
            .flex_row()
            .gap(spacing.sp_2)
            .items_center()
            .child(row_actions::open_unity_button(
                theme,
                locales,
                language,
                project,
                statuses.get(path.as_str()),
                guard,
                loading,
                true,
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
                invalid_button || loading,
                cx,
            ))
            .child(row_actions::row_menu_ellipsis(theme, &path, cx)),
    );

    row
}
