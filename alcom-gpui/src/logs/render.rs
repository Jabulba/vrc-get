/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was distributed under the License.
 */

//! The log viewer's render (ticket #018): the old `ManageLogsHeading`'s
//! `HNavBar` (the title, the search box, the level-filter dropdown, the
//! log-directory button, the auto-scroll toggle) and the `LogsListCard`'s
//! `ScrollableCardTable` (the header row and the entry rows).
//!
//! Geometry contracts come from the old markup and the `log-light`
//! baseline: the header cells are 44.5px (the 12.8px `<small>` label
//! inside the 16px strut), the rows 48px (12px padding around the 24px
//! line box), the time column content-sized (the old `table-auto`), the
//! level column the fixed 112px, and the message column the leftover.
//! gpui has no sticky header — the header scrolls with the content
//! (a documented residual; the captures fit).

use crate::i18n::{Language, LocaleSet, Values};
use crate::logs::{
    LogScreen, entry_key, format_log_time, is_near_bottom, level_name, message_first_line,
    message_is_long, message_rest,
};
use crate::projects::icons::{Icon, svg_bytes};
use crate::projects::search_field::{self, FocusedFieldElement};
use crate::projects::table;
use crate::projects_view::ProjectsView;
use crate::theme::Theme;
use crate::view_actions::{on_logs_click, on_view_action, on_view_open_change};
use crate::widgets::button::{Button, ButtonVariant, ghost_hover_bg};
use crate::widgets::dropdown::{Dropdown, MenuItem};
use crate::widgets::form::Card;
use crate::widgets::tinted_shadow;
use alcom_core::logging::{LogEntry, LogLevel};
use gpui::{
    Context, Div, FontWeight, InteractiveElement, ParentElement, Pixels,
    StatefulInteractiveElement, Styled, Window, div, px, svg,
};

/// The level menu's items in the old menu's order. The old Trace entry
/// stays commented out: no trace-level logs reach the frontend.
const MENU_LEVELS: [LogLevel; 4] = [
    LogLevel::Info,
    LogLevel::Warn,
    LogLevel::Error,
    LogLevel::Debug,
];

/// The `<small>` label of a header cell: `0.8em` of the 16px base (the
/// projects table's `header_label_size`).
fn header_label_size(theme: &Theme) -> Pixels {
    px(theme.typography.base.as_f32() * 0.8)
}

/// The old `getFontColorClass`: the level's color — Warn warning, Error
/// destructive, Debug info, everything else inherits the card's face.
fn level_color(theme: &Theme, level: LogLevel) -> gpui::Rgba {
    match level {
        LogLevel::Warn => theme.colors.warning,
        LogLevel::Error => theme.colors.destructive,
        LogLevel::Debug => theme.colors.info,
        _ => theme.colors.card_foreground,
    }
}

/// The old row icon: Info, OctagonAlert (Warn), CircleX (Error), BugOff
/// (Debug), Info for everything else.
fn level_icon(level: LogLevel) -> Icon {
    match level {
        LogLevel::Warn => Icon::OctagonAlert,
        LogLevel::Error => Icon::CircleX,
        LogLevel::Debug => Icon::BugOff,
        _ => Icon::Info,
    }
}

/// The navbar: the old `HNavBar className="shrink-0"` card with the
/// title + search leading group and the filter/menu/directory/toggle
/// trailing group.
pub fn navbar(
    screen: &mut LogScreen,
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    cx: &mut Context<ProjectsView>,
) -> Div {
    let colors = &theme.colors;
    let spacing = &theme.spacing;
    let radii = &theme.radii;
    let t = |key: &'static str| locales.t(language, key, &Values::new()).into_owned();

    // `HNavBarText`: `-me-2 h-9 px-3` wrapping the bold title; the
    // negative right margin pulls the search box 8px closer.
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
                .child(t("logs")),
        );

    // The search field (the old `SearchBox className="w-max grow"`).
    let search_fh = screen
        .search_fh
        .get_or_insert_with(|| cx.focus_handle())
        .clone();
    // Unslotted (log/index.tsx:173): the box's own `compact:h-8` applies.
    let search =
        search_field::search_field(theme, locales, language, screen.search(), &search_fh, false);
    let search = FocusedFieldElement::new(search_fh, cx.entity().clone(), search);

    // `leading`: `flex items-center gap-2 me-auto grow shrink h-full`.
    let leading = div()
        .flex()
        .items_center()
        .gap(spacing.sp_2)
        .flex_1()
        .child(title)
        .child(search);

    // The level-filter dropdown: the old `HNavBarButton className="shrink-0
    // p-3"` trigger (the default solid variant) over the four checkbox
    // items. The old item's `onSelect` preventDefaults: picking never
    // closes the menu.
    let trigger = screen.level_trigger_handle(cx);
    let mut item_handles = Vec::new();
    let mut items: Vec<MenuItem> = Vec::new();
    for level in MENU_LEVELS {
        item_handles.push(screen.level_menu_handle(items.len(), cx));
        let weak = cx.entity().downgrade();
        let mut item = MenuItem::new(level_name(level))
            .checked(screen.levels().contains(&level))
            .keep_open();
        let color = match level {
            LogLevel::Warn => Some(colors.warning),
            LogLevel::Error => Some(colors.destructive),
            LogLevel::Debug => Some(colors.info),
            _ => None,
        };
        if let Some(color) = color {
            item = item.label_color(color);
        }
        item = item.on_select(on_view_action(&weak, move |view, cx| {
            if let Some(logs) = view.logs.as_mut() {
                logs.toggle_level(level);
            }
            cx.notify();
        }));
        items.push(item);
    }
    let weak_open = cx.entity().downgrade();
    let level_menu = Dropdown::new(
        "alcom-logs-level",
        t("logs:manage:select logs level"),
        items,
        &item_handles,
    )
    .trigger_variant(ButtonVariant::Default)
    .trigger_padding(spacing.sp_3)
    .trigger_handle(&trigger)
    .open(screen.level_menu_open())
    .on_open_change(on_view_open_change(&weak_open, |open, view, cx| {
        if let Some(logs) = view.logs.as_mut() {
            logs.set_level_menu_open(open);
        }
        cx.notify();
    }))
    .trigger_navbar()
    .build(theme);

    // The log-directory button: the old default-variant `HNavBarButton`.
    let open_directory = Button::new("alcom-logs-open-directory", t("settings:button:open logs"))
        .variant(ButtonVariant::Default)
        .on_click(cx.listener(|this, _event, _window, _cx| {
            if let Some(logs) = this.logs.as_mut() {
                logs.open_logs_folder();
            }
        }))
        .navbar()
        .build(theme);

    // The auto-scroll toggle: hand-built because the old button is a ghost
    // whose face flips with the state — `bg-secondary border border-primary`
    // on, `bg-transparent` off — and the kit button carries no background.
    // The old base rule forces `size-4` on the `w-5 h-5` icon (16px).
    let mut toggle = div()
        .h(spacing.h_9)
        .px(spacing.sp_3)
        .flex()
        .items_center()
        .rounded(radii.md)
        .text_color(colors.accent_foreground)
        .cursor_pointer()
        .hover(|style| style.bg(ghost_hover_bg(theme)));
    if screen.auto_scroll() {
        toggle = toggle
            .bg(colors.secondary)
            .border(spacing.h_px)
            .border_color(colors.primary);
    }
    let weak_toggle = cx.entity().downgrade();
    toggle
        .interactivity()
        .on_click(on_logs_click(&weak_toggle, |logs, cx| {
            logs.toggle_auto_scroll();
            cx.notify();
        }));
    let toggle = toggle.child(
        div().w(px(16.0)).h(px(16.0)).child(
            svg()
                .data(&svg_bytes(
                    Icon::ArrowDownFromLine,
                    colors.accent_foreground,
                ))
                .text_color(colors.accent_foreground)
                .w_full()
                .h_full(),
        ),
    );

    // `trailing`: `flex items-center gap-2 ms-auto flex-wrap justify-end h-full`.
    let trailing = div()
        .flex()
        .items_center()
        .gap(spacing.sp_2)
        .flex_wrap()
        .justify_end()
        .child(level_menu)
        .child(open_directory)
        .child(toggle);

    // The navbar inner: `mx-auto flex flex-wrap items-center justify-between
    // text-primary gap-2 w-full`.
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

    // The navbar card: the old `HNavBar` Card (`rounded-xl border bg-card
    // text-card-foreground shadow-xs`) with `shrink-0 px-2 py-2 w-full`.
    div()
        .w_full()
        .flex_shrink_0()
        .rounded(radii.lg)
        .border(spacing.h_px)
        .border_color(colors.border)
        .bg(colors.card)
        .text_color(colors.card_foreground)
        .shadow(vec![tinted_shadow(
            &theme.shadows.xs,
            colors.derived_shadow_xs,
            1.0,
        )])
        // The old `HNavBar` Card: `px-2 py-2 compact:p-1`
        // (components/layout.tsx:48-50).
        .p(if theme.compact {
            spacing.sp_1
        } else {
            spacing.sp_2
        })
        .child(inner)
}

/// The entries table: the old `ScrollableCardTable` — the card, the header
/// row, and one row per visible entry.
pub fn card(
    window: &mut Window,
    screen: &mut LogScreen,
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    cx: &mut Context<ProjectsView>,
) -> Div {
    let spacing = &theme.spacing;
    let t = |key: &'static str| locales.t(language, key, &Values::new()).into_owned();

    // The old auto-scroll effect (deps `[logsShown, autoScroll]`): when the
    // toggle is on and the list is not near the bottom, snap to the bottom.
    if screen.pending_auto_scroll {
        // The old effect ran post-layout with real bounds; a frame without
        // a client height keeps the arm for the next one.
        let client = screen.scroll.bounds().size.height.as_f32();
        if client > 0.0 {
            screen.pending_auto_scroll = false;
            if screen.auto_scroll() {
                let max_offset = screen.scroll.max_offset().y.as_f32();
                let scroll_top = screen.scroll.offset().y.as_f32();
                if !is_near_bottom(client + max_offset, scroll_top, client) {
                    screen.scroll.scroll_to_bottom();
                }
            }
        }
    }

    let entries = screen.visible();

    // The old `table-auto` column sizing: the time column takes its widest
    // cell (the `min-w-32` floor), the level column the fixed `w-28`, and
    // the message column the leftover. The fourth, empty header cell is the
    // scroll gutter the old `ScrollArea` reserves (20px in the baseline).
    let cell_padding = spacing.sp_2_5.as_f32() * 2.0;
    let mut time_width: f32 = 128.0;
    for entry in &entries {
        let text = format_log_time(entry.time());
        let measured = table::measure(window, &text, theme.typography.base, FontWeight::NORMAL);
        time_width = time_width.max(cell_padding + measured.as_f32());
    }
    let time_width = px(time_width);

    let header = div()
        .flex()
        .flex_row()
        .w_full()
        .child(header_cell(theme, Some(time_width), t("logs:time")))
        .child(header_cell(theme, Some(px(112.0)), t("logs:level")))
        .child(header_cell(theme, None, t("logs:message")))
        .child(header_cell(theme, Some(px(20.0)), String::new()));

    let mut rows = div().flex().flex_col().w_full();
    for (index, entry) in entries.into_iter().enumerate() {
        rows = rows.child(log_row(screen, theme, entry, index, time_width, cx));
    }

    let viewport = div()
        .flex()
        .flex_col()
        .w_full()
        .h_full()
        // The old `ScrollArea` viewport; the auto-scroll handle. A plain
        // `Div` carries no fluent `track_scroll` (it lives on
        // `StatefulInteractiveElement`), so the viewport takes an id and
        // becomes a `Stateful<Div>`.
        .id("alcom-logs-viewport")
        .overflow_y_scroll()
        .track_scroll(&screen.scroll)
        .child(header)
        .child(rows)
        // The old `pb-2.5` spacer below the table.
        .child(div().h(spacing.sp_2_5));

    Card::new()
        .child(viewport)
        .build(theme)
        .overflow_hidden()
        .h_full()
        .w_full()
}

/// One header cell: `p-2.5` with the primary bottom border, the secondary
/// face, and the 12.8px label (`leading-none`).
fn header_cell(theme: &Theme, width: Option<Pixels>, label: String) -> Div {
    let colors = &theme.colors;
    let spacing = &theme.spacing;
    let label_size = header_label_size(theme);
    let mut cell = div()
        .h(px(44.5))
        .p(spacing.sp_2_5)
        .border_b(spacing.h_px)
        .border_color(colors.primary)
        .bg(colors.secondary)
        .text_color(colors.secondary_foreground)
        .flex()
        .items_center();
    cell = match width {
        Some(width) => cell.w(width),
        // The message column flexes: the old table gives it the leftover.
        None => cell.flex_1(),
    };
    cell.child(
        div()
            .text_size(label_size)
            .line_height(label_size)
            .font_weight(FontWeight::NORMAL)
            .child(label),
    )
}

/// One entry row: the old `tr` with the `even:bg-secondary/30` zebra (the
/// 0-based odd rows), the time cell, the icon + level cell, and the
/// message cell.
fn log_row(
    screen: &LogScreen,
    theme: &Theme,
    entry: &LogEntry,
    index: usize,
    time_width: Pixels,
    cx: &mut Context<ProjectsView>,
) -> Div {
    let colors = &theme.colors;
    let spacing = &theme.spacing;
    let base = theme.typography.base;
    let line = theme.typography.line_base();

    // The old cells: `px-2.5 py-3 compact:py-1` (-logs-list-card.tsx:94).
    let mut row = div().flex().flex_row().w_full().py(if theme.compact {
        spacing.sp_1
    } else {
        spacing.sp_3
    });
    if index % 2 == 1 {
        row = row.bg(colors.secondary.opacity(0.3));
    }

    // The time cell: `px-2.5 py-3 min-w-32 w-32`, content-sized column.
    row = row.child(
        div().w(time_width).px(spacing.sp_2_5).child(
            div()
                .text_size(base)
                .line_height(line)
                .child(format_log_time(entry.time())),
        ),
    );

    // The level cell: `px-2.5 py-3 min-w-28 w-28` with the 20px icon and
    // the colored level name.
    let level_color = level_color(theme, entry.level());
    row = row.child(
        div()
            .w(px(112.0))
            .px(spacing.sp_2_5)
            .flex()
            .flex_row()
            .items_center()
            .gap(spacing.sp_2)
            .child(
                div().w(px(20.0)).h(px(20.0)).child(
                    svg()
                        .data(&svg_bytes(level_icon(entry.level()), level_color))
                        .text_color(level_color)
                        .w_full()
                        .h_full(),
                ),
            )
            .child(
                div()
                    .text_size(base)
                    .line_height(line)
                    .font_weight(FontWeight::NORMAL)
                    .text_color(level_color)
                    .child(level_name(entry.level())),
            ),
    );

    // The message cell: `px-2.5 py-3 min-w-32 w-full whitespace-pre`. The
    // old `isLong` rows collapse into a `details`: the summary carries the
    // first line plus the ellipsis, the body the rest. The old ellipsis
    // block's negative line-height margins are an uncaptured artifact (no
    // fixture message reaches three lines); the disclosure renders plainly.
    let message = entry.message();
    let mut cell = div().flex_1().min_w(px(128.0)).px(spacing.sp_2_5);
    if message_is_long(message) {
        let key = entry_key(entry);
        let open = screen.expanded.contains(&key);
        let weak = cx.entity().downgrade();
        let mut summary = div().flex().flex_col().cursor_pointer();
        summary
            .interactivity()
            .on_click(on_logs_click(&weak, move |logs, cx| {
                logs.toggle_expanded(&key);
                cx.notify();
            }));
        summary = summary.child(
            div()
                .text_size(base)
                .line_height(line)
                .child(message_first_line(message).to_string()),
        );
        if !open {
            summary = summary.child(div().text_size(base).line_height(line).child("..."));
        }
        cell = cell.child(summary);
        if open {
            let mut body = div();
            for line_text in message_rest(message).split('\n') {
                body = body.child(
                    div()
                        .text_size(base)
                        .line_height(line)
                        .child(line_text.to_string()),
                );
            }
            cell = cell.child(body);
        }
    } else {
        for line_text in message.split('\n') {
            cell = cell.child(
                div()
                    .text_size(base)
                    .line_height(line)
                    .child(line_text.to_string()),
            );
        }
    }
    row = row.child(cell);
    row
}
