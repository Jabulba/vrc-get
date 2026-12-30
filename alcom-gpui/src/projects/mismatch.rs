//! The project-list mismatch dialog — the old UI's `MismatchDialogContent`
//! (`app/_main/projects/-project-list-mismatch.tsx`).
//!
//! The old table is a CSS grid (`1em 1fr min-content min-content
//! min-content`) with invisible sizer rows; here the three right columns are
//! measured once and built as fixed-width cells: source is the widest of
//! Source/VCC/ALCOM, keep/remove the wider of their label and the 16px
//! checkbox, each plus the `p-1` cell padding. Zebra striping is the old
//! `nth-child(even_of_.project-row)` — 1-based over rendered rows; the
//! `border-t-2` separators are not project rows and never shift parity.

use alcom_core::operations::projects::TauriProjects;
use gpui::prelude::*;
use gpui::{ClickEvent, Context, Div, FontWeight, Pixels, Stateful, Styled, Window, div, px, svg};

use crate::i18n::{Language, LocaleSet, Values};
use crate::projects::icons::{Icon, svg_bytes};
use crate::projects::table;
use crate::projects_view::ProjectsView;
use crate::theme::Theme;
use crate::widgets::button::{Button, ButtonSize};
use crate::widgets::tinted_shadow;

/// The old `containsIntermediate` / `invertIndeterminate` tri-state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckState {
    False,
    True,
    Indeterminate,
}

/// The old `containsIntermediate`: false when nothing is kept, true when
/// everything is, indeterminate when mixed.
pub fn contains_intermediate(keep: &[String], values: &[String]) -> CheckState {
    let has_contains = values.iter().any(|value| keep.contains(value));
    let has_missing = values.iter().any(|value| !keep.contains(value));
    match (has_contains, has_missing) {
        (false, _) => CheckState::False,
        (true, false) => CheckState::True,
        (true, true) => CheckState::Indeterminate,
    }
}

/// The old `invertIndeterminate`: indeterminate stays, everything else
/// flips.
pub fn invert_check(state: CheckState) -> CheckState {
    match state {
        CheckState::Indeterminate => CheckState::Indeterminate,
        CheckState::True => CheckState::False,
        CheckState::False => CheckState::True,
    }
}

/// The dialog content: description, mismatch table, footer. `projects`
/// supplies the two mismatch lists; `keep` is the set of paths the user
/// still keeps (both lists minus the removed ones).
pub fn content(
    window: &mut Window,
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    projects: &TauriProjects,
    keep: &[String],
    cx: &mut Context<ProjectsView>,
) -> Div {
    let colors = &theme.colors;
    let spacing = &theme.spacing;
    let effects = &theme.effects;
    let radii = &theme.radii;
    let base = theme.typography.base;

    let t = |key: &'static str| locales.t(language, key, &Values::new()).into_owned();

    let only_vcc: Vec<String> = projects
        .only_in_vcc()
        .iter()
        .map(|project| project.path().to_string())
        .collect();
    let only_alcom: Vec<String> = projects
        .only_in_vrc_get()
        .iter()
        .map(|project| project.path().to_string())
        .collect();

    // The old `<br/>` becomes `\n` in the rich text, so each line is its own
    // div inheriting the natural line height and muted-foreground (the old
    // `DialogDescription` carries no leading class).
    let description_text = locales
        .translate_rich(
            language,
            "projects:dialog:mismatch-found:description",
            &Values::new()
                .var("only_in_vcc", only_vcc.len() as i64)
                .var("only_in_vrc_get", only_alcom.len() as i64),
        )
        .to_plain_text();
    let description = div()
        .text_size(base)
        .line_height(theme.typography.line_base())
        .text_color(colors.muted_foreground)
        .children(
            description_text
                .split('\n')
                .map(|line| div().child(line.to_string())),
        );

    // Column widths: the old min-content columns sized by their widest
    // occupant plus the cell's `p-1` padding. `ceil` guards the measure-
    // then-fit boundary: a column exactly as wide as its shaped text wraps
    // the header ("Remove" did, inflating the row by a full line), while
    // WebKit fits min-content exactly — ceil stays within a pixel of it.
    let cell_pad = spacing.sp_1 * 2.0;
    let source_w = table::measure(window, &t("general:source"), base, FontWeight::NORMAL)
        .max(table::measure(window, "VCC", base, FontWeight::NORMAL))
        .max(table::measure(window, "ALCOM", base, FontWeight::NORMAL))
        .ceil()
        + cell_pad;
    let keep_w = table::measure(
        window,
        &t("projects:dialog:mismatch-project-table:keep"),
        base,
        FontWeight::NORMAL,
    )
    .max(spacing.size_4)
    .ceil()
        + cell_pad;
    let remove_w = table::measure(
        window,
        &t("projects:dialog:mismatch-project-table:remove"),
        base,
        FontWeight::NORMAL,
    )
    .max(spacing.size_4)
    .ceil()
        + cell_pad;

    // The hand-built checkbox: `size-4 rounded-[4px] border border-primary
    // shadow-xs`; checked paints `bg-primary` with a 14px Check icon in
    // primary-foreground, indeterminate keeps the icon (the old
    // `text-primary-foreground` only applies to checked), unchecked in dark
    // gets `bg-input/30`. The kit's `Checkbox` is bool-only and paints a
    // `✓` glyph, so this stays local.
    let check_icon = |color: gpui::Rgba| -> Div {
        div().child(
            svg()
                .data(&svg_bytes(Icon::Check, color))
                .text_color(color)
                .w(spacing.size_3_5)
                .h(spacing.size_3_5),
        )
    };
    let checkbox = |state: CheckState| -> Div {
        let mut box_div = div()
            .w(spacing.size_4)
            .h(spacing.size_4)
            .flex_shrink_0()
            .rounded(radii.checkbox)
            .border(spacing.h_px)
            .border_color(colors.primary)
            .shadow(vec![tinted_shadow(
                &theme.shadows.xs,
                colors.derived_shadow_xs,
                1.0,
            )])
            .flex()
            .items_center()
            .justify_center();
        match state {
            CheckState::True => {
                box_div = box_div
                    .bg(colors.primary)
                    .child(check_icon(colors.primary_foreground));
            }
            CheckState::Indeterminate => {
                box_div = box_div.child(check_icon(colors.foreground));
            }
            CheckState::False => {
                if theme.is_dark {
                    box_div = box_div.bg(colors.input.opacity(effects.input_dark_bg_alpha));
                }
            }
        }
        box_div
    };

    // A `p-1 flex justify-center` text cell; the old header cells are plain
    // (left-aligned), the toggle-row source cell centers.
    let text_cell = |width: Pixels, text: String, centered: bool| -> Div {
        let mut cell = div()
            .w(width)
            .p(spacing.sp_1)
            .text_size(base)
            .line_height(theme.typography.line_base());
        if centered {
            cell = cell.flex().justify_center();
        }
        cell.child(text)
    };

    // A checkbox cell. The old `onCheckedChange` only acts when the new
    // state is checked: the keep box adds every path not yet kept, the
    // remove box every path still kept (clicking a checked box is a no-op).
    let check_cell = |width: Pixels,
                      state: CheckState,
                      id: String,
                      add: bool,
                      paths: Vec<String>|
     -> Stateful<Div> {
        let cell = div()
            .id(id)
            .w(width)
            .p(spacing.sp_1)
            .flex()
            .justify_center()
            .child(checkbox(state));
        if add {
            cell.on_click(cx.listener(
                move |this, _: &ClickEvent, _: &mut Window, cx: &mut Context<ProjectsView>| {
                    for path in &paths {
                        if !this.keep_projects.contains(path) {
                            this.toggle_mismatch_keep(path);
                        }
                    }
                    cx.notify();
                },
            ))
        } else {
            cell.on_click(cx.listener(
                move |this, _: &ClickEvent, _: &mut Window, cx: &mut Context<ProjectsView>| {
                    for path in &paths {
                        if this.keep_projects.contains(path) {
                            this.toggle_mismatch_keep(path);
                        }
                    }
                    cx.notify();
                },
            ))
        }
    };

    let row_start = |zebra: bool| -> Div {
        let row = div().flex().flex_row().w_full();
        if zebra { row.bg(colors.secondary) } else { row }
    };

    // Header row (1-based count: odd, so no zebra).
    let mut table_div = div().flex().flex_col().w_full();
    let mut row_count = 0usize;
    row_count += 1;
    table_div = table_div.child(
        row_start(row_count.is_multiple_of(2))
            .child(
                div()
                    .flex_1()
                    .p(spacing.sp_1)
                    .flex()
                    .justify_center()
                    .text_size(base)
                    .line_height(theme.typography.line_base())
                    .child(t("general:project-path")),
            )
            .child(text_cell(source_w, t("general:source"), false))
            .child(text_cell(
                keep_w,
                t("projects:dialog:mismatch-project-table:keep"),
                false,
            ))
            .child(text_cell(
                remove_w,
                t("projects:dialog:mismatch-project-table:remove"),
                false,
            )),
    );

    // One group per non-empty list: `border-t-2` separator, bold title row
    // with tri-state group checkboxes, then the project rows.
    let groups: [(&Vec<String>, &str, &str); 2] = [
        (
            &only_vcc,
            "vcc",
            "projects:dialog:mismatch-project-table:only in vcc",
        ),
        (
            &only_alcom,
            "alcom",
            "projects:dialog:mismatch-project-table:only in alcom",
        ),
    ];
    for (paths, group_key, title_key) in groups {
        if paths.is_empty() {
            continue;
        }
        table_div = table_div.child(div().w_full().border_t(px(2.0)).border_color(colors.border));

        row_count += 1;
        let group_state = contains_intermediate(keep, paths);
        table_div = table_div.child(
            row_start(row_count.is_multiple_of(2))
                .child(
                    div()
                        .flex_1()
                        .p(spacing.sp_1)
                        .text_size(base)
                        .line_height(theme.typography.line_base())
                        .font_weight(FontWeight::BOLD)
                        .child(t(title_key)),
                )
                .child(text_cell(source_w, String::new(), true))
                .child(check_cell(
                    keep_w,
                    group_state,
                    format!("alcom-mismatch-keep-{group_key}"),
                    true,
                    paths.clone(),
                ))
                .child(check_cell(
                    remove_w,
                    invert_check(group_state),
                    format!("alcom-mismatch-remove-{group_key}"),
                    false,
                    paths.clone(),
                )),
        );

        for path in paths {
            row_count += 1;
            let state = contains_intermediate(keep, std::slice::from_ref(path));
            table_div = table_div.child(
                row_start(row_count.is_multiple_of(2))
                    // The old 1em indent column.
                    .child(div().w(spacing.size_4))
                    .child(
                        div()
                            .flex_1()
                            .p(spacing.sp_1)
                            .text_size(base)
                            .line_height(theme.typography.line_base())
                            .child(path.clone()),
                    )
                    .child(text_cell(
                        source_w,
                        if group_key == "vcc" {
                            "VCC".to_string()
                        } else {
                            "ALCOM".to_string()
                        },
                        true,
                    ))
                    .child(check_cell(
                        keep_w,
                        state,
                        format!("alcom-mismatch-keep-{path}"),
                        true,
                        vec![path.clone()],
                    ))
                    .child(check_cell(
                        remove_w,
                        invert_check(state),
                        format!("alcom-mismatch-remove-{path}"),
                        false,
                        vec![path.clone()],
                    )),
            );
        }
    }

    // Footer: `sm:flex-row sm:justify-end gap-2` with the two `sm` buttons.
    let footer = div()
        .flex()
        .flex_row()
        .justify_end()
        .gap(spacing.sp_2)
        .child(
            Button::new("alcom-mismatch-apply", t("projects:dialog:apply changes"))
                .size(ButtonSize::Sm)
                .on_click(cx.listener(|this, _: &ClickEvent, _: &mut Window, cx| {
                    this.apply_mismatch(cx);
                }))
                .build(theme),
        )
        .child(
            Button::new(
                "alcom-mismatch-check-later",
                t("projects:dialog:check later"),
            )
            .size(ButtonSize::Sm)
            .on_click(cx.listener(|this, _: &ClickEvent, _: &mut Window, cx| {
                this.check_later_mismatch(cx);
            }))
            .build(theme),
        );

    div()
        .flex()
        .flex_col()
        .gap(spacing.sp_4)
        .w_full()
        .child(description)
        .child(table_div)
        .child(footer)
}
