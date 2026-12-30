/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL-2.0.
 */

//! The packages page's render: the tab-selector navbar, the three tab
//! tables (repositories, user packages, templates), the dialogs and the
//! anchored menus — the port of `vrc-get-gui/app/_main/packages/`.
//!
//! Layout derivations (the old UI's resolved boxes are the parity gate's
//! ground truth, extract-page baseline at 1440×900):
//! - the old tables are `table-auto w-full`: every column takes its max
//!   content and the unpinned columns share the table's leftover in
//!   proportion to those maxes (`ColumnBox::Share`), the `w-0`/`w-min`
//!   columns stay pinned to their content and the templates' `w-full` name
//!   column absorbs all the leftover (`ColumnBox::Flex`);
//! - the repositories' drag list sits in a `-12px`-margin wrapper so the
//!   kit row's `px-3` padding lands the row content exactly on the old
//!   table's content box; the card clips the overhang;
//! - the builtin rows, the separator and the template/user-package rows
//!   render as plain columns at the same coordinates.
//!
//! Carried skips and approximations (the ticket report carries them):
//! tooltips, the template editor dialog (a logged seam), the drag
//! autoscroll, the page-enter animations, the drag ghost (the kit's chip
//! versus the old row clone), the grip cell's `cursor-move`
//! (`CursorStyle` has no move/not-allowed cursors), the native
//! `<details>` marker (a chevron stands in), the `list-disc` markers (a
//! bullet character row), and the override dialog's dates (the port's
//! `date_string` is UTC; the old `dateToString` is local — dialogs are
//! outside the geometry gate).

use gpui::prelude::*;
use gpui::{
    AnyElement, Context, Div, ElementId, Entity, FontWeight, IntoElement, SharedString, Stateful,
    WeakEntity, Window, div, px, svg,
};

use alcom_core::operations::packages::{
    TauriDownloadRepository, TauriRepositoriesInfo, TauriRepositoryDescriptor, TauriUserPackage,
};
use alcom_core::operations::projects::TauriProjectCreationInformation;

use crate::i18n::{Language, LocaleSet, RichStyle, Values};
use crate::projects::icons::{Icon, svg_bytes, svg_bytes_filled_with_width, svg_bytes_with_width};
use crate::projects::listing::{date_string, format_date_offset};
use crate::projects::search_field::{FocusedFieldElement, search_field};
use crate::projects::table::{ColumnBox, measure};
use crate::projects_view::ProjectsView;
use crate::theme::Theme;
use crate::view_actions::{on_packages_click, on_view_action, on_view_click, on_view_open_change};
use crate::widgets::button::{Button, ButtonIcon, ButtonSize, ButtonVariant, split_pair};
use crate::widgets::context_menu::ContextMenu;
use crate::widgets::dialog::Dialog;
use crate::widgets::dropdown::MenuItem;
use crate::widgets::form::{Card, Checkbox};
use crate::widgets::input::Input;
use crate::widgets::progress::Progress;
use crate::widgets::reorder::DragReorderList;
use crate::widgets::tinted_shadow;

use super::{
    AddRepositoryDialog, HeaderRow, ImportDialog, PackagesDialog, PackagesScreen, PackagesTab,
    TabLoad, repositories, templates, user_packages,
};

/// The hover group the template row belongs to: the not-favorited or
/// disabled star is invisible until its row is hovered (the old `group` +
/// `group-hover:opacity-100`).
const ROW_GROUP: &str = "alcom-packages-row";

// The old tables' `table-auto` sizing: each column's max content — the
// `<th>` label or the widest cell, plus the cell's padding — is the
// column's flex basis, and the unpinned columns grow with that same
// weight, so the table's leftover width lands on them in proportion to
// their maxes: the old `table-auto` distribution (the 1440×900 baselines
// resolve to exactly these shares). The pinned columns (`w-0`, `w-3`,
// `w-min`) stay fixed at their content.

/// The repositories table's columns: the checkbox, name and URL columns
/// share the leftover; the `w-0` actions and grip columns stay pinned.
#[derive(Clone, Copy)]
struct RepoWidths {
    checkbox: gpui::Pixels,
    name: gpui::Pixels,
    url: gpui::Pixels,
    actions: gpui::Pixels,
    grip: gpui::Pixels,
}

/// The repositories table's column widths over the rows the old table
/// renders (the built-in rows plus the search-visible user rows).
fn repo_widths(
    window: &Window,
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    names: &[String],
    urls: &[Option<String>],
) -> RepoWidths {
    let t = |key: &'static str| locales.t(language, key, &Values::new()).into_owned();
    let base = theme.typography.base;
    let spacing = &theme.spacing;
    // The cells' `p-2` (8px a side) and the header's `px-2.5`.
    let cell_pad = spacing.sp_2.as_f32() * 2.0;
    let head_pad = spacing.sp_2_5.as_f32() * 2.0;
    let label = px(base.as_f32() * 0.8);
    let mut name =
        head_pad + measure(window, &t("general:name"), label, FontWeight::NORMAL).as_f32();
    let mut url = head_pad
        + measure(
            window,
            &t("vpm repositories:url"),
            label,
            FontWeight::NORMAL,
        )
        .as_f32();
    for (name_text, url_text) in names.iter().zip(urls.iter()) {
        name = name.max(cell_pad + measure(window, name_text, base, FontWeight::NORMAL).as_f32());
        if let Some(url_text) = url_text {
            url = url.max(cell_pad + measure(window, url_text, base, FontWeight::NORMAL).as_f32());
        }
    }
    RepoWidths {
        // The checkbox column: the 16px `size-4` checkbox in the `p-2`
        // cell (the header's empty label is narrower).
        checkbox: px(cell_pad + spacing.sp_4.as_f32()),
        name: px(name),
        url: px(url),
        // The `w-0` columns: the 36px icon button and the 20px grip.
        actions: px(cell_pad + spacing.h_9.as_f32()),
        grip: px(cell_pad + spacing.sp_5.as_f32()),
    }
}

/// The old row height: the cells' `p-2` (8px) around the 36px actions;
/// compact swaps to `py-1` + `h-8` (repositories/index.tsx:660).
fn repo_row_height(theme: &Theme) -> f32 {
    if theme.compact { 40.0 } else { 52.0 }
}

/// The templates table's columns: the star (`w-3`) and the actions
/// (`w-min`) stay pinned, the name (`w-full`) absorbs the leftover and
/// the id / last-modified / category columns stay at their max content.
#[derive(Clone, Copy)]
struct TemplateWidths {
    star: gpui::Pixels,
    id: gpui::Pixels,
    last_modified: gpui::Pixels,
    category: gpui::Pixels,
    actions: gpui::Pixels,
}

/// The templates table's column widths over the rendered templates.
fn template_widths(
    window: &Window,
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    ordered: &[&alcom_core::operations::projects::TauriProjectTemplateInfo],
    now_ms: i64,
) -> TemplateWidths {
    let t = |key: &'static str| locales.t(language, key, &Values::new()).into_owned();
    let base = theme.typography.base;
    let spacing = &theme.spacing;
    // The cells' `p-1.5` (6px a side) and the header's `px-2.5`.
    let cell_pad = spacing.sp_1_5.as_f32() * 2.0;
    let head_pad = spacing.sp_2_5.as_f32() * 2.0;
    let label = px(base.as_f32() * 0.8);
    let mut id = head_pad + measure(window, &t("templates:id"), label, FontWeight::NORMAL).as_f32();
    let mut last_modified = head_pad
        + measure(
            window,
            &t("general:last modified"),
            label,
            FontWeight::NORMAL,
        )
        .as_f32();
    let mut category =
        head_pad + measure(window, &t("templates:category"), label, FontWeight::NORMAL).as_f32();
    for template in ordered {
        let id_text = match templates::template_display_id(&template.id) {
            Some(display_id) => display_id.to_string(),
            None => t("template:no id"),
        };
        id = id.max(cell_pad + measure(window, &id_text, base, FontWeight::NORMAL).as_f32());
        let last_modified_text =
            match templates::update_date_millis(template.update_date.as_deref()) {
                Some(millis) => {
                    let (key, count) = format_date_offset(millis, now_ms);
                    locales
                        .t(language, key, &Values::new().count(count))
                        .into_owned()
                }
                None => t("general:unknown date"),
            };
        last_modified = last_modified.max(
            cell_pad + measure(window, &last_modified_text, base, FontWeight::NORMAL).as_f32(),
        );
        let category_text = t(templates::category_label_key(templates::template_category(
            &template.id,
        )));
        category = category
            .max(cell_pad + measure(window, &category_text, base, FontWeight::NORMAL).as_f32());
    }
    TemplateWidths {
        // The `w-3` star cell: 12px of padding around the 24px star
        // button; the `w-min` actions cell: the 36px remove button and
        // the 36px ellipsis trigger.
        star: px(cell_pad + 24.0),
        id: px(id),
        last_modified: px(last_modified),
        category: px(category),
        actions: px(cell_pad + spacing.h_9.as_f32() * 2.0),
    }
}

/// The old row height: the cells' `p-1.5` (6px) around the 36px actions;
/// compact swaps to `py-1` + `h-8` (templates/index.tsx:266).
fn template_row_height(theme: &Theme) -> f32 {
    if theme.compact { 40.0 } else { 48.0 }
}

/// The user-packages table's columns: the name, path and version columns
/// share the leftover; the `w-0` remove column stays pinned.
#[derive(Clone, Copy)]
struct UserPackageWidths {
    name: gpui::Pixels,
    path: gpui::Pixels,
    version: gpui::Pixels,
    remove: gpui::Pixels,
}

/// The user-packages table's column widths over the rendered packages.
fn user_package_widths(
    window: &Window,
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    packages: &[TauriUserPackage],
) -> UserPackageWidths {
    let t = |key: &'static str| locales.t(language, key, &Values::new()).into_owned();
    let base = theme.typography.base;
    let spacing = &theme.spacing;
    // The cells' `p-1.5` (6px a side) and the header's `px-2.5`.
    let cell_pad = spacing.sp_1_5.as_f32() * 2.0;
    let head_pad = spacing.sp_2_5.as_f32() * 2.0;
    let label = px(base.as_f32() * 0.8);
    let mut name =
        head_pad + measure(window, &t("general:name"), label, FontWeight::NORMAL).as_f32();
    let mut path =
        head_pad + measure(window, &t("user packages:path"), label, FontWeight::NORMAL).as_f32();
    let mut version =
        head_pad + measure(window, &t("general:version"), label, FontWeight::NORMAL).as_f32();
    for package in packages {
        name = name.max(
            cell_pad
                + measure(
                    window,
                    user_packages::display_name(package),
                    base,
                    FontWeight::NORMAL,
                )
                .as_f32(),
        );
        path =
            path.max(cell_pad + measure(window, &package.path, base, FontWeight::NORMAL).as_f32());
        version = version.max(
            cell_pad
                + measure(
                    window,
                    &user_packages::version_string(&package.package.version),
                    base,
                    FontWeight::NORMAL,
                )
                .as_f32(),
        );
    }
    UserPackageWidths {
        name: px(name),
        path: px(path),
        version: px(version),
        // The `w-0` column: the 36px icon button.
        remove: px(cell_pad + spacing.h_9.as_f32()),
    }
}

/// The old row height: the cells' `p-1.5` (6px) around the 36px actions;
/// compact swaps to `py-1` + `h-8` (user-packages/index.tsx:193).
fn user_package_row_height(theme: &Theme) -> f32 {
    if theme.compact { 40.0 } else { 48.0 }
}

/// The old `SearchBox`'s intrinsic width (`w-max` over its placeholder).
const SEARCH_FIELD_WIDTH: f32 = 252.0;

/// The green/red the old add-header rows' circle buttons hardcode
/// (`<CirclePlus color="green">`, `<CircleMinus color="red">`); the
/// palette has no green/red token, so the literals mirror the old UI.
const ADD_BUTTON_GREEN: gpui::Rgba = gpui::Rgba {
    r: 0.0,
    g: 0.5,
    b: 0.0,
    a: 1.0,
};
const REMOVE_BUTTON_RED: gpui::Rgba = gpui::Rgba {
    r: 1.0,
    g: 0.0,
    b: 0.0,
    a: 1.0,
};

// ---------------------------------------------------------------------------
// Navbar
// ---------------------------------------------------------------------------

/// The `HNavBar` card with the tab selector and the per-tab trailing
/// controls.
pub fn navbar(
    window: &mut Window,
    screen: &mut PackagesScreen,
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    cx: &mut Context<ProjectsView>,
) -> Div {
    let colors = &theme.colors;
    let spacing = &theme.spacing;

    // The old inner: `mx-auto flex flex-wrap items-center justify-between
    // text-primary gap-2 w-full` with the leading `grow` and the trailing
    // `ms-auto`.
    let inner = div()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .text_color(colors.primary)
        .gap(spacing.sp_2)
        .w_full()
        .child(
            div()
                .flex()
                .items_center()
                .gap(spacing.sp_2)
                .flex_1()
                .child(tab_selector(window, screen, theme, locales, language, cx)),
        )
        .child(trailing(screen, theme, locales, language, cx));

    // The navbar card: the old `HNavBar` Card (`rounded-xl border bg-card
    // text-card-foreground shadow-xs`) with `shrink-0 px-2 py-2 w-full`.
    div()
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

/// The tab selector: the old `grid grid-cols-3 gap-1.5 bg-secondary p-1
/// rounded-md -m-1` of equal-width buttons. The port uses a flex row of
/// equal columns sized from the widest label's max-content plus the
/// buttons' `px-3`.
fn tab_selector(
    window: &mut Window,
    screen: &PackagesScreen,
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    cx: &mut Context<ProjectsView>,
) -> Div {
    let colors = &theme.colors;
    let spacing = &theme.spacing;
    let active = screen.tab();

    let labels: Vec<(PackagesTab, SharedString)> = PackagesTab::ALL
        .iter()
        .map(|tab| {
            (
                *tab,
                locales
                    .t(language, tab.label_key(), &Values::new())
                    .into_owned()
                    .into(),
            )
        })
        .collect();
    let mut label_w = 0.0f32;
    for (_, label) in &labels {
        label_w =
            label_w.max(measure(window, label, theme.typography.base, FontWeight::BOLD).as_f32());
    }
    let col_w = px(label_w + spacing.sp_3.as_f32() * 2.0);

    let mut grid = div()
        .flex()
        .items_center()
        .gap(spacing.sp_1_5)
        .bg(colors.secondary)
        .p(spacing.sp_1)
        .rounded(theme.radii.md)
        // The old `-m-1 compact:m-0`: eat one unit of the navbar's
        // padding in normal mode; compact keeps the margin at zero.
        .m(if theme.compact {
            px(0.0)
        } else {
            px(-spacing.sp_1.as_f32())
        });

    let weak = cx.entity().downgrade();
    for (tab, label) in labels {
        let mut button = div()
            .id(ElementId::named_usize("alcom-packages-tab", tab.index()))
            .w(col_w)
            // The old `h-9 compact:h-8` (-tab-selector.tsx:65).
            .h(if theme.compact {
                spacing.h_8
            } else {
                spacing.h_9
            })
            .px(spacing.sp_3)
            .flex()
            .items_center()
            .justify_center()
            .rounded(theme.radii.sm)
            .text_size(theme.typography.base)
            .font_weight(FontWeight::BOLD)
            .text_color(colors.primary)
            .cursor_pointer()
            .hover(|style| style.bg(colors.background))
            .child(gpui::StyledText::new(label));
        if tab == active {
            button = button.bg(colors.background);
        }
        button = button.on_click(on_packages_click(&weak, move |packages, cx| {
            packages.select_tab(tab);
            cx.notify();
        }));
        grid = grid.child(button);
    }

    // The old leading wrapper: `flex items-center`.
    div().flex().items_center().child(grid)
}

/// The tab's trailing controls: the repositories' search plus the add
/// split, the templates' create split, or the user-packages' single add
/// button.
fn trailing(
    screen: &mut PackagesScreen,
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    cx: &mut Context<ProjectsView>,
) -> Div {
    let spacing = &theme.spacing;
    let t = |key: &'static str| locales.t(language, key, &Values::new()).into_owned();
    let weak = cx.entity().downgrade();

    let mut trailing = div()
        .flex()
        .items_center()
        .gap(spacing.sp_2)
        .flex_wrap()
        .justify_end();

    match screen.tab() {
        PackagesTab::Repositories => {
            // The old `SearchBox` with `w-max grow`: the input's intrinsic
            // width is the search field's fixed 252px.
            let search_fh = screen
                .search_fh
                .get_or_insert_with(|| cx.focus_handle())
                .clone();
            // Unslotted (repositories/index.tsx:460): the box's own
            // `compact:h-8` applies.
            let field = search_field(theme, locales, language, screen.search(), &search_fh, false);
            trailing = trailing.child(div().w(px(SEARCH_FIELD_WIDTH)).child(
                FocusedFieldElement::new(search_fh, cx.entity().clone(), field),
            ));
            trailing = trailing.child(div().flex().child(split_button(
                theme,
                &t("vpm repositories:button:add repository"),
                false,
                on_packages_click(&weak, |packages, cx| {
                    packages.open_add_dialog();
                    cx.notify();
                }),
                on_view_click(&weak, |view, event, cx| {
                    let position = ContextMenu::position_from_event(event);
                    if let Some(screen) = view.packages.as_mut() {
                        screen.chevron_menu_at = position;
                        cx.notify();
                    }
                }),
            )));
        }
        PackagesTab::Templates => {
            let loading = screen.creation_load_state().is_loading();
            trailing = trailing.child(div().flex().child(split_button(
                theme,
                &t("templates:create template"),
                loading,
                on_packages_click(&weak, |packages, _cx| {
                    // The old button opens the template
                    // editor — the logged seam.
                    packages.template_editor_seam("create", "");
                }),
                on_view_click(&weak, |view, event, cx| {
                    let position = ContextMenu::position_from_event(event);
                    if let Some(screen) = view.packages.as_mut() {
                        screen.chevron_menu_at = position;
                        cx.notify();
                    }
                }),
            )));
        }
        PackagesTab::UserPackages => {
            let add = Button::new(
                "alcom-packages-add-package",
                t("user packages:button:add package"),
            )
            .on_click(on_packages_click(&weak, |packages, cx| {
                packages.start_add_user_packages();
                cx.notify();
            }))
            .navbar()
            .build(theme);
            trailing = trailing.child(add);
        }
    }
    trailing
}

/// The old `flex divide-x` split (the kit's [`split_pair`] chrome): two
/// `HNavBarButton`s — the main with `rounded-r-none`
/// (repositories/index.tsx:468, templates/index.tsx:100) and a chevron
/// with `rounded-l-none` (the old `pl-2 pr-2` loses to the base's
/// `has-[>svg]:px-3`, resolving to the kit's 12px chevron padding). The
/// pair's border boxes land the divider at the segment junction (the old
/// resolved boxes: label [1228.31, 1379) with the 1px border inside its
/// box, chevron [1379, 1419)).
fn split_button(
    theme: &Theme,
    label: &str,
    disabled: bool,
    on_label: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
    on_chevron: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> Div {
    let colors = &theme.colors;
    let spacing = &theme.spacing;
    let add = Button::new("alcom-packages-split-main", label.to_string())
        .rounded_right_none()
        .disabled(disabled)
        .on_click(on_label)
        .navbar()
        .build(theme);
    let chevron = Button::icon_only("alcom-packages-split-chevron")
        .size(ButtonSize::Default)
        .icon(ButtonIcon::new(
            svg_bytes(Icon::ChevronDown, colors.primary_foreground),
            px(16.0),
            colors.primary_foreground,
        ))
        .px(spacing.sp_3, spacing.sp_3)
        .rounded_left_none()
        .on_click(on_chevron)
        .navbar()
        .build(theme);
    split_pair(theme, add, chevron)
}

// ---------------------------------------------------------------------------
// Body
// ---------------------------------------------------------------------------

/// The main area: the tab's table, or the shared loading card / the
/// error card. (Deviation: the old repositories and user-packages pages
/// suspend the whole page — no navbar — while their query loads; the port
/// keeps the navbar and shows the loading card in the main area, the
/// treatment the projects/settings screens use.)
pub fn body(
    window: &mut Window,
    screen: &mut PackagesScreen,
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    cx: &mut Context<ProjectsView>,
) -> Div {
    let t = |key: &'static str| locales.t(language, key, &Values::new()).into_owned();
    match screen.tab() {
        PackagesTab::Repositories => {
            let load = screen.repos_load_state();
            match load.data() {
                Some(info) => {
                    repositories_table(window, screen.search(), info, theme, locales, language, cx)
                }
                None => match load {
                    TabLoad::Failed(message) => error_card(theme, message),
                    _ => crate::widgets::loading_card(theme, &t("general:loading...")),
                },
            }
        }
        PackagesTab::UserPackages => {
            let load = screen.user_packages_load_state();
            match load.data() {
                Some(packages) => {
                    user_packages_table(window, packages, theme, locales, language, cx)
                }
                None => match load {
                    TabLoad::Failed(message) => error_card(theme, message),
                    _ => crate::widgets::loading_card(theme, &t("general:loading...")),
                },
            }
        }
        PackagesTab::Templates => {
            let load = screen.creation_load_state();
            match load.data() {
                Some(creation) => templates_table(
                    window,
                    creation,
                    screen.now_ms(),
                    theme,
                    locales,
                    language,
                    cx,
                ),
                None => match load {
                    TabLoad::Failed(message) => error_card(theme, message),
                    _ => crate::widgets::loading_card(theme, &t("general:loading...")),
                },
            }
        }
    }
}

/// The failed-load card: the raw thrown message as base-size text inside
/// the shadow-none card (the settings screen's error card).
fn error_card(theme: &Theme, message: &str) -> Div {
    let spacing = &theme.spacing;
    let colors = &theme.colors;
    div()
        .w_full()
        .p(spacing.sp_4)
        .rounded(theme.radii.lg)
        .border(spacing.h_px)
        .border_color(colors.border)
        .bg(colors.card)
        .text_color(colors.card_foreground)
        .overflow_hidden()
        .child(
            div()
                .text_size(theme.typography.base)
                .child(message.to_string()),
        )
}

// ---------------------------------------------------------------------------
// Shared cells
// ---------------------------------------------------------------------------

/// The old sticky `<th>`: `px-2.5 py-1.5` with the primary bottom border
/// and the secondary background; the `<small className="font-normal
/// leading-none">` label renders at 0.8× the base size. The old box
/// measures 37px at parity: 12px padding + a 24px line + the 1px rule;
/// gpui truncates fractional boxes where the old rows round up.
fn header_cell(theme: &Theme, column: ColumnBox, label: Option<String>) -> Div {
    let colors = &theme.colors;
    let spacing = &theme.spacing;
    let mut cell = column.apply(div().h(px(37.0)));
    cell = cell
        .p(spacing.sp_2_5)
        .border_b(spacing.h_px)
        .border_color(colors.primary)
        .flex()
        .items_center()
        .bg(colors.secondary)
        .text_color(colors.secondary_foreground);
    if let Some(label) = label {
        cell = cell
            .text_size(px(theme.typography.base.as_f32() * 0.8))
            .child(div().whitespace_nowrap().child(label));
    }
    cell
}

/// The star column's header cell: the 16px star in the secondary
/// foreground (the old `<Star className="size-4"/>` inheriting the th's
/// color).
fn star_header_cell(theme: &Theme, column: ColumnBox) -> Div {
    let colors = &theme.colors;
    let spacing = &theme.spacing;
    header_cell(theme, column, None).child(
        div().w(spacing.sp_4).h(spacing.sp_4).child(
            svg()
                .data(&svg_bytes(Icon::Star, colors.secondary_foreground))
                .text_color(colors.secondary_foreground)
                .w_full()
                .h_full(),
        ),
    )
}

/// A base-size, non-wrapping text cell's content (the old
/// `<p className="font-normal">`).
fn cell_text(theme: &Theme, content: String) -> Div {
    div()
        .text_size(theme.typography.base)
        .whitespace_nowrap()
        .child(content)
}

/// The old `ul.list-disc.pl-6`: gpui has no list rendering, so the marker
/// is a bullet character ahead of each item (documented approximation —
/// the dialogs are outside the geometry gate).
fn bullet_list(theme: &Theme, items: Vec<String>) -> Div {
    let spacing = &theme.spacing;
    let mut list = div().flex().flex_col().pl(spacing.sp_6);
    for item in items {
        list = list.child(
            div()
                .flex()
                .flex_row()
                .gap(spacing.sp_1)
                .child(div().text_size(theme.typography.base).child("•"))
                .child(cell_text(theme, item)),
        );
    }
    list
}

// ---------------------------------------------------------------------------
// Repositories table
// ---------------------------------------------------------------------------

/// One repository's row data (precomputed for the drag list's `'static`
/// row renderer).
#[derive(Clone)]
struct RepoRowData {
    repo_id: String,
    index: usize,
    display_name: String,
    url: Option<String>,
}

/// The repositories table: the thead, the builtin rows, the separator and
/// the drag-reorderable user rows inside the card.
fn repositories_table(
    window: &Window,
    search: &str,
    info: &TauriRepositoriesInfo,
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    cx: &mut Context<ProjectsView>,
) -> Div {
    let colors = &theme.colors;
    let t = |key: &'static str| locales.t(language, key, &Values::new()).into_owned();
    let weak = cx.entity().downgrade();

    // The row data and the search-visible user rows first: the old table
    // sizes its columns from the rows it renders — the built-in rows
    // included.
    let row_data: Vec<RepoRowData> = info
        .user_repositories
        .iter()
        .map(|repo| RepoRowData {
            repo_id: repo.id.to_string(),
            index: repo.index,
            display_name: repo.display_name.clone(),
            url: repo.url.clone(),
        })
        .collect();
    let visible = repositories::visible_user_repos(&info.user_repositories, search);
    let builtins = repositories::builtin_repositories(
        info.use_official_repository,
        info.use_curated_repository,
    );
    let mut names: Vec<String> = builtins.iter().map(|builtin| t(builtin.name_key)).collect();
    let mut urls: Vec<Option<String>> = builtins
        .iter()
        .map(|builtin| Some(builtin.url.to_string()))
        .collect();
    for index in &visible {
        names.push(row_data[*index].display_name.clone());
        urls.push(row_data[*index].url.clone());
    }
    let widths = repo_widths(window, theme, locales, language, &names, &urls);

    // The old thead: five sticky cells; the checkbox, actions and grip
    // columns carry no label.
    let header = div()
        .flex()
        .flex_row()
        .w_full()
        .child(header_cell(theme, ColumnBox::Share(widths.checkbox), None))
        .child(header_cell(
            theme,
            ColumnBox::Share(widths.name),
            Some(t("general:name")),
        ))
        .child(header_cell(
            theme,
            ColumnBox::Share(widths.url),
            Some(t("vpm repositories:url")),
        ))
        .child(header_cell(theme, ColumnBox::Fixed(widths.actions), None))
        .child(header_cell(theme, ColumnBox::Fixed(widths.grip), None));
    let mut column = div().flex().flex_col().w_full().child(header);

    // The builtin rows: `canRemove=false` — the X is disabled and the grip
    // faded; the visibility checkbox still toggles (the old UI wires
    // `onCheckedChange` unconditionally) and reads the hidden list. The
    // zebra index is the builtin's own row index (the old `rowIndex`).
    let builtin_count = builtins.len();
    let hidden = info.hidden_user_repositories.clone();
    for (index, builtin) in builtins.iter().enumerate() {
        column = column.child(repository_row(
            theme,
            &weak,
            widths,
            index,
            RepoRowData {
                repo_id: builtin.repo_id.to_string(),
                index: 0,
                display_name: t(builtin.name_key),
                url: Some(builtin.url.to_string()),
            },
            false,
            !hidden.iter().any(|id| id.as_str() == builtin.repo_id),
        ));
    }
    if repositories::separator_present(info.use_official_repository, info.use_curated_repository) {
        // The old separator `<tr>`: `h-px bg-primary/10 p-0` across all
        // five columns.
        column = column.child(div().h(px(1.0)).w_full().bg(colors.primary.opacity(0.1)));
    }

    // The user rows ride the drag-reorder list (the old dnd-kit's
    // `SortableContext`). The -12px margins pull the kit list out so its
    // rows' `px-3` padding lands the content exactly on the old table's
    // content box; the card clips the overhang.
    let labels: Vec<SharedString> = visible
        .iter()
        .map(|index| row_data[*index].display_name.clone().into())
        .collect();

    let list = DragReorderList::new(
        "alcom-packages-repositories",
        labels,
        px(repo_row_height(theme)),
    )
    .row_renderer({
        let weak = weak.clone();
        let theme_owned = *theme;
        let row_data = row_data.clone();
        let visible = visible.clone();
        let hidden = hidden.clone();
        move |index| {
            let original = visible[index];
            let data = row_data[original].clone();
            let selected = !hidden.contains(&data.repo_id);
            repository_row(
                &theme_owned,
                &weak,
                widths,
                builtin_count + original,
                data,
                true,
                selected,
            )
            .into_any_element()
        }
    })
    .on_reorder({
        let weak = weak.clone();
        let visible = visible.clone();
        move |from, to, _window, app| {
            // The kit's indices are positions in the visible
            // (search-filtered) list; the screen's reorder takes
            // full-list indices. Identical when no rows are filtered
            // out (the capture and the common case); approximate when
            // rows are hidden between the drop targets (documented
            // deviation — the old dnd-kit worked on the full list).
            let from = visible.get(from).copied().unwrap_or(from);
            let to = visible
                .get(to)
                .copied()
                .unwrap_or_else(|| visible.len().saturating_sub(1));
            if from == to {
                return;
            }
            if let Some(view) = weak.upgrade() {
                view.update(app, |view, cx| {
                    if let Some(screen) = view.packages.as_mut() {
                        screen.reorder(from, to);
                        cx.notify();
                    }
                });
            }
        }
    })
    .build(theme);
    column = column.child(div().mx(-theme.spacing.sp_3).child(list));

    Card::new()
        .build(theme)
        .overflow_hidden()
        .h_full()
        .w_full()
        .child(column)
}

/// One repository row: the checkbox, name and URL cells, the remove
/// button and the grip handle.
fn repository_row(
    theme: &Theme,
    weak: &WeakEntity<ProjectsView>,
    widths: RepoWidths,
    visual_index: usize,
    data: RepoRowData,
    interactive: bool,
    selected: bool,
) -> Div {
    let colors = &theme.colors;
    let spacing = &theme.spacing;

    let mut row = div()
        .flex()
        .flex_row()
        .w_full()
        .items_center()
        .h(px(repo_row_height(theme)));
    if visual_index % 2 == 1 {
        // The old `tr`'s `bg-secondary/30` zebra.
        row = row.bg(colors.secondary.opacity(0.3));
    }

    // The checkbox cell: the old row wraps the checkbox in a label and
    // wires `onCheckedChange` on every row — builtin rows included.
    let repo_id = data.repo_id.clone();
    let checkbox = Checkbox::new(
        format!("alcom-packages-repo-visibility-{}", data.repo_id),
        selected,
    )
    .on_change(on_view_open_change(weak, move |checked, view, cx| {
        if let Some(screen) = view.packages.as_mut() {
            screen.toggle_visibility(repo_id.clone(), checked);
            cx.notify();
        }
    }));
    row = row.child(
        ColumnBox::Share(widths.checkbox)
            .apply(div().px(spacing.sp_2).flex().items_center())
            .child(checkbox.build(theme)),
    );

    // The name cell.
    row = row.child(
        ColumnBox::Share(widths.name)
            .apply(
                div()
                    .px(spacing.sp_2)
                    .flex()
                    .items_center()
                    .overflow_hidden(),
            )
            .child(cell_text(theme, data.display_name.clone())),
    );

    // The URL cell (an old `table-auto` share column); a repository
    // without a URL renders the empty paragraph.
    row = row.child(
        ColumnBox::Share(widths.url)
            .apply(
                div()
                    .px(spacing.sp_2)
                    .flex()
                    .items_center()
                    .overflow_hidden(),
            )
            .child(cell_text(theme, data.url.clone().unwrap_or_default())),
    );

    // The remove cell: the ghost icon button with the destructive circle
    // (disabled on the builtin rows).
    let mut remove = Button::icon_only(ElementId::named_usize(
        "alcom-packages-repo-remove",
        visual_index,
    ))
    .variant(ButtonVariant::Ghost)
    .size(ButtonSize::Icon)
    .disabled(!interactive)
    .icon(ButtonIcon::new(
        svg_bytes(Icon::CircleX, colors.destructive),
        px(20.0),
        colors.destructive,
    ));
    if interactive {
        let display_name = data.display_name.clone();
        let repo_id = data.repo_id.clone();
        let index = data.index;
        remove = remove.on_click(on_packages_click(weak, move |packages, cx| {
            packages.open_remove_repo(display_name.clone(), index, repo_id.clone());
            cx.notify();
        }));
    }
    row = row.child(
        ColumnBox::Fixed(widths.actions)
            .apply(div().px(spacing.sp_2).flex().items_center())
            .child(remove.build(theme)),
    );

    // The grip cell: the 20px handle in the muted foreground, faded on the
    // builtin rows (the old `cursor-move`/`cursor-not-allowed` has no
    // gpui `CursorStyle` equivalent).
    let grip = div().w(spacing.sp_5).h(spacing.sp_5).child(
        svg()
            .data(&svg_bytes(Icon::GripVertical, colors.muted_foreground))
            .text_color(colors.muted_foreground)
            .w_full()
            .h_full(),
    );
    row = row.child(
        ColumnBox::Fixed(widths.grip)
            .apply(div().px(spacing.sp_2).flex().items_center())
            .child(if interactive { grip } else { grip.opacity(0.5) }),
    );

    row
}

// ---------------------------------------------------------------------------
// User packages table
// ---------------------------------------------------------------------------

/// The user-packages table.
fn user_packages_table(
    window: &Window,
    packages: &[TauriUserPackage],
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    cx: &mut Context<ProjectsView>,
) -> Div {
    let t = |key: &'static str| locales.t(language, key, &Values::new()).into_owned();
    let weak = cx.entity().downgrade();
    let widths = user_package_widths(window, theme, locales, language, packages);

    let header = div()
        .flex()
        .flex_row()
        .w_full()
        .child(header_cell(
            theme,
            ColumnBox::Share(widths.name),
            Some(t("general:name")),
        ))
        .child(header_cell(
            theme,
            ColumnBox::Share(widths.path),
            Some(t("user packages:path")),
        ))
        .child(header_cell(
            theme,
            ColumnBox::Share(widths.version),
            Some(t("general:version")),
        ))
        .child(header_cell(theme, ColumnBox::Fixed(widths.remove), None));

    let mut rows = div().flex().flex_col().w_full().child(header);
    for (index, package) in packages.iter().enumerate() {
        rows = rows.child(user_package_row(
            theme,
            &weak,
            widths,
            index,
            user_packages::display_name(package).to_string(),
            package.path.clone(),
            user_packages::version_string(&package.package.version),
        ));
    }

    Card::new()
        .build(theme)
        .overflow_hidden()
        .h_full()
        .w_full()
        .child(rows)
}

/// One user-package row: the name, path and version cells and the remove
/// button.
fn user_package_row(
    theme: &Theme,
    weak: &WeakEntity<ProjectsView>,
    widths: UserPackageWidths,
    index: usize,
    display_name: String,
    path: String,
    version: String,
) -> Div {
    let colors = &theme.colors;
    let spacing = &theme.spacing;

    let mut row = div()
        .flex()
        .flex_row()
        .w_full()
        .items_center()
        .h(px(user_package_row_height(theme)));
    if index % 2 == 1 {
        row = row.bg(colors.secondary.opacity(0.3));
    }

    row = row.child(
        ColumnBox::Share(widths.name)
            .apply(
                div()
                    .px(spacing.sp_1_5)
                    .flex()
                    .items_center()
                    .overflow_hidden(),
            )
            .child(cell_text(theme, display_name.clone())),
    );
    row = row.child(
        ColumnBox::Share(widths.path)
            .apply(
                div()
                    .px(spacing.sp_1_5)
                    .flex()
                    .items_center()
                    .overflow_hidden(),
            )
            .child(cell_text(theme, path.clone())),
    );
    row = row.child(
        ColumnBox::Share(widths.version)
            .apply(
                div()
                    .px(spacing.sp_1_5)
                    .flex()
                    .items_center()
                    .overflow_hidden(),
            )
            .child(cell_text(theme, version)),
    );

    let remove = Button::icon_only(ElementId::named_usize(
        "alcom-packages-user-package-remove",
        index,
    ))
    .variant(ButtonVariant::Ghost)
    .size(ButtonSize::Icon)
    .icon(ButtonIcon::new(
        svg_bytes(Icon::CircleX, colors.destructive),
        px(20.0),
        colors.destructive,
    ))
    .on_click(on_packages_click(weak, move |packages, cx| {
        packages.open_remove_user_package(display_name.clone(), path.clone());
        cx.notify();
    }))
    .build(theme);
    row = row.child(
        ColumnBox::Fixed(widths.remove)
            .apply(div().px(spacing.sp_1_5).flex().items_center())
            .child(remove),
    );

    row
}

// ---------------------------------------------------------------------------
// Templates table
// ---------------------------------------------------------------------------

/// The templates table: favorites first within each category
/// (`templatesOrdered`).
fn templates_table(
    window: &Window,
    creation: &TauriProjectCreationInformation,
    now_ms: i64,
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    cx: &mut Context<ProjectsView>,
) -> Div {
    let weak = cx.entity().downgrade();

    let favorites = creation.favorite_templates();
    let ordered = templates::templates_ordered(creation.templates(), favorites);
    let ordered_templates: Vec<&alcom_core::operations::projects::TauriProjectTemplateInfo> =
        ordered
            .iter()
            .map(|template_index| &creation.templates()[*template_index])
            .collect();
    let widths = template_widths(window, theme, locales, language, &ordered_templates, now_ms);

    let header = div()
        .flex()
        .flex_row()
        .w_full()
        .child(star_header_cell(theme, ColumnBox::Fixed(widths.star)))
        .child(header_cell(
            theme,
            ColumnBox::Flex,
            Some(
                locales
                    .t(language, "general:name", &Values::new())
                    .into_owned(),
            ),
        ))
        .child(header_cell(
            theme,
            ColumnBox::Fixed(widths.id),
            Some(
                locales
                    .t(language, "templates:id", &Values::new())
                    .into_owned(),
            ),
        ))
        .child(header_cell(
            theme,
            ColumnBox::Fixed(widths.last_modified),
            Some(
                locales
                    .t(language, "general:last modified", &Values::new())
                    .into_owned(),
            ),
        ))
        .child(header_cell(
            theme,
            ColumnBox::Fixed(widths.category),
            Some(
                locales
                    .t(language, "templates:category", &Values::new())
                    .into_owned(),
            ),
        ))
        .child(header_cell(theme, ColumnBox::Fixed(widths.actions), None));

    let mut rows = div().flex().flex_col().w_full().child(header);
    for (visual_index, template) in ordered_templates.iter().enumerate() {
        rows = rows.child(template_row(
            theme,
            locales,
            language,
            &weak,
            widths,
            visual_index,
            template,
            favorites,
            now_ms,
        ));
    }

    Card::new()
        .build(theme)
        .overflow_hidden()
        .h_full()
        .w_full()
        .child(rows)
}

#[allow(clippy::too_many_arguments)]
/// One template row: the favorite star, name, id, last-modified and
/// category cells plus the remove button and the ellipsis menu trigger.
fn template_row(
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    weak: &WeakEntity<ProjectsView>,
    widths: TemplateWidths,
    visual_index: usize,
    template: &alcom_core::operations::projects::TauriProjectTemplateInfo,
    favorites: &[String],
    now_ms: i64,
) -> Div {
    let colors = &theme.colors;
    let spacing = &theme.spacing;
    let t = |key: &'static str| locales.t(language, key, &Values::new()).into_owned();

    let category = templates::template_category(&template.id);
    let favorite = favorites.iter().any(|id| id == &template.id);

    let mut row = div()
        .flex()
        .flex_row()
        .w_full()
        .items_center()
        .h(px(template_row_height(theme)))
        .group(ROW_GROUP);
    if visual_index % 2 == 1 {
        row = row.bg(colors.secondary.opacity(0.3));
    }

    // The star cell.
    row = row.child(
        ColumnBox::Fixed(widths.star)
            .apply(div().px(spacing.sp_1_5).flex().items_center())
            .child(template_favorite_star(
                theme,
                &template.id,
                favorite,
                templates::favorite_disabled(category),
                weak,
            )),
    );

    // The name cell: the three named builtins' localized name over the
    // template's display name.
    let name = match templates::template_name_key(&template.id) {
        Some(key) => t(key),
        None => template.display_name.clone(),
    };
    row = row.child(
        ColumnBox::Flex
            .apply(
                div()
                    .min_w(px(0.0))
                    .px(spacing.sp_1_5)
                    .flex()
                    .items_center()
                    .overflow_hidden(),
            )
            .child(cell_text(theme, name)),
    );

    // The id cell: the displayable id, or the faded placeholder.
    let id_cell = match templates::template_display_id(&template.id) {
        Some(display_id) => cell_text(theme, display_id.to_string()),
        None => cell_text(theme, t("template:no id")).opacity(0.5),
    };
    row = row.child(
        ColumnBox::Fixed(widths.id)
            .apply(
                div()
                    .px(spacing.sp_1_5)
                    .flex()
                    .items_center()
                    .overflow_hidden(),
            )
            .child(id_cell),
    );

    // The last-modified cell: the relative date, or the faded unknown.
    let last_modified =
        templates::update_date_millis(template.update_date.as_deref()).map(|millis| {
            let (key, count) = format_date_offset(millis, now_ms);
            locales
                .t(language, key, &Values::new().count(count))
                .into_owned()
        });
    let last_modified_cell = match last_modified {
        Some(text) => cell_text(theme, text),
        None => cell_text(theme, t("general:unknown date")).opacity(0.5),
    };
    row = row.child(
        ColumnBox::Fixed(widths.last_modified)
            .apply(
                div()
                    .px(spacing.sp_1_5)
                    .flex()
                    .items_center()
                    .overflow_hidden(),
            )
            .child(last_modified_cell),
    );

    // The category cell.
    row = row.child(
        ColumnBox::Fixed(widths.category)
            .apply(
                div()
                    .px(spacing.sp_1_5)
                    .flex()
                    .items_center()
                    .overflow_hidden(),
            )
            .child(cell_text(theme, t(templates::category_label_key(category)))),
    );

    // The actions cell: the remove button (ALCOM templates only) and the
    // ellipsis trigger (builtin templates render it disabled).
    let remove_enabled = templates::remove_enabled(category);
    let remove = Button::icon_only(ElementId::named_usize(
        "alcom-packages-template-remove",
        visual_index,
    ))
    .variant(ButtonVariant::Ghost)
    .size(ButtonSize::Icon)
    .disabled(!remove_enabled)
    .icon(ButtonIcon::new(
        svg_bytes(Icon::CircleX, colors.destructive),
        px(20.0),
        colors.destructive,
    ));
    let mut remove_cell =
        ColumnBox::Fixed(widths.actions).apply(div().px(spacing.sp_1_5).flex().items_center());
    if remove_enabled {
        let id = template.id.clone();
        let display_name = template.display_name.clone();
        let remove = remove.on_click(on_packages_click(weak, move |packages, cx| {
            packages.open_remove_template(display_name.clone(), id.clone());
            cx.notify();
        }));
        remove_cell = remove_cell.child(remove.build(theme));
    } else {
        remove_cell = remove_cell.child(remove.build(theme));
    }
    remove_cell = remove_cell.child(template_menu_ellipsis(
        theme,
        &template.id,
        category != templates::TemplateCategory::Builtin,
        weak,
    ));
    row = row.child(remove_cell);

    row
}

/// The template row's favorite star: the same visual contract as the
/// projects screen's `FavoriteStarButton` (filled when favorited, faded
/// outline on hover, `StarOff` when disabled), toggling the packages
/// screen's favorite.
fn template_favorite_star(
    theme: &Theme,
    template_id: &str,
    favorite: bool,
    disabled: bool,
    weak: &WeakEntity<ProjectsView>,
) -> Stateful<Div> {
    let colors = &theme.colors;
    let spacing = &theme.spacing;
    let foreground = colors.foreground;
    let faded = foreground.opacity(0.3);

    let mut control = div()
        .id(ElementId::Name(SharedString::from(format!(
            "alcom-packages-template-favorite-{template_id}"
        ))))
        .w(spacing.sp_4)
        .h(spacing.sp_4)
        .cursor_pointer();
    if disabled || !favorite {
        control = control
            .opacity(0.0)
            .group_hover(ROW_GROUP, |style| style.opacity(1.0))
            .hover(|style| style.opacity(1.0));
    }
    let (bytes, color) = if disabled {
        (
            svg_bytes_with_width(Icon::StarOff, faded, if favorite { 1.5 } else { 3.0 }),
            faded,
        )
    } else if favorite {
        (
            svg_bytes_filled_with_width(Icon::Star, foreground, 1.5),
            foreground,
        )
    } else {
        (svg_bytes_with_width(Icon::Star, faded, 3.0), faded)
    };
    let mut star = svg().data(&bytes).text_color(color).w_full().h_full();
    if !disabled && !favorite {
        star = star.hover(|style| style.text_color(foreground));
    }
    let mut control = control.child(div().w_full().h_full().child(star));
    if !disabled {
        let id = template_id.to_string();
        let target = !favorite;
        control = control.on_click(on_packages_click(weak, move |packages, cx| {
            packages.toggle_favorite(id.clone(), target);
            cx.notify();
        }));
    }
    control
}

/// The template row's ellipsis trigger: the old ghost icon button with
/// `hover:bg-primary/10 text-primary` (36px, 20px primary icon); builtin
/// templates render it disabled with no menu.
fn template_menu_ellipsis(
    theme: &Theme,
    template_id: &str,
    enabled: bool,
    weak: &WeakEntity<ProjectsView>,
) -> Stateful<Div> {
    let colors = &theme.colors;
    let spacing = &theme.spacing;
    let radii = &theme.radii;

    let mut trigger = div()
        .id(ElementId::Name(SharedString::from(format!(
            "alcom-packages-template-menu-{template_id}"
        ))))
        .w(spacing.h_9)
        .h(spacing.h_9)
        .rounded(radii.md)
        .flex()
        .items_center()
        .justify_center()
        .text_color(colors.primary);
    if enabled {
        trigger = trigger
            .cursor_pointer()
            .hover(|style| style.bg(colors.primary.opacity(0.1)));
    } else {
        // The old `EllipsisButton disabled`: faded, non-interactive.
        trigger = trigger.opacity(0.5);
    }
    let mut trigger = trigger.child(
        div().w(spacing.sp_5).h(spacing.sp_5).child(
            svg()
                .data(&svg_bytes(Icon::Ellipsis, colors.primary))
                .text_color(colors.primary)
                .w_full()
                .h_full(),
        ),
    );
    if enabled {
        let id = template_id.to_string();
        trigger = trigger.on_click(on_view_click(weak, move |view, event, cx| {
            let position = ContextMenu::position_from_event(event);
            if let Some(screen) = view.packages.as_mut() {
                screen.row_menu_at = position.map(|position| (id.clone(), position));
                cx.notify();
            }
        }));
    }
    trigger
}

// ---------------------------------------------------------------------------
// Dialogs
// ---------------------------------------------------------------------------

/// The open dialog's panel (the old single dialogs): one at a time, each
/// closing through the screen's `cancel_dialog` (the import download's
/// cancel aborts the worker — the old `callAsyncCommand` cancel).
pub fn dialogs(
    window: &mut Window,
    screen: &mut PackagesScreen,
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    cx: &mut Context<ProjectsView>,
) -> Option<Stateful<Div>> {
    let t = |key: &'static str| locales.t(language, key, &Values::new()).into_owned();
    let weak = cx.entity().downgrade();
    let entity = cx.entity().clone();
    // The old `max-h-[50vh]` scroll bodies.
    let scroll_max = px((window.viewport_size().height.as_f32() * 0.5).max(0.0));

    // The add dialog's url autofocus (the old Radix dialog focuses the
    // first tabbable element on open).
    if screen.pending_url_focus
        && matches!(
            screen.dialog(),
            Some(PackagesDialog::AddRepository(
                AddRepositoryDialog::Entering { .. }
            ))
        )
    {
        screen.pending_url_focus = false;
        let handle = screen.url_fh.get_or_insert_with(|| cx.focus_handle());
        handle.focus(window, cx);
    }

    // The add-repository flow.
    if let Some(PackagesDialog::AddRepository(AddRepositoryDialog::Entering {
        url,
        rows,
        headers_open,
    })) = screen.dialog()
    {
        let url = url.clone();
        let rows = rows.clone();
        let headers_open = *headers_open;
        let can_confirm = screen.can_confirm_add();
        screen
            .header_fhs
            .resize_with(rows.len() * 2, || cx.focus_handle());
        let header_fhs = screen.header_fhs.clone();
        let url_fh = screen
            .url_fh
            .get_or_insert_with(|| cx.focus_handle())
            .clone();
        let content = div()
            .flex()
            .flex_col()
            .child(dialog_paragraph(
                theme,
                t("vpm repositories:dialog:enter repository info"),
            ))
            .child(FocusedFieldElement::<ProjectsView>::new(
                url_fh.clone(),
                entity.clone(),
                div().child(
                    Input::new("alcom-packages-add-url", url)
                        .placeholder("https://vpm.anatawa12.com/vpm.json")
                        .focus_handle(&url_fh)
                        .build(theme),
                ),
            ))
            .child(add_headers_disclosure(
                theme,
                &t("vpm repositories:dialog:headers"),
                headers_open,
                &weak,
            ));
        let mut content = content;
        if headers_open {
            content = content.child(add_headers_table(
                theme,
                &rows,
                scroll_max,
                &header_fhs,
                &entity,
                &weak,
                &t,
            ));
            let validation = repositories::validate_headers(&rows);
            if validation.invalid_names {
                content = content.child(dialog_hint(
                    theme,
                    t("vpm repositories:hint:invalid header names"),
                ));
            }
            if validation.invalid_values {
                content = content.child(dialog_hint(
                    theme,
                    t("vpm repositories:hint:invalid header values"),
                ));
            }
            if validation.duplicate_names {
                content = content.child(dialog_hint(
                    theme,
                    t("vpm repositories:hint:duplicate headers"),
                ));
            }
        }
        let footer = dialog_footer(
            theme,
            vec![
                dialog_cancel_button(theme, locales, language, &weak).into_any_element(),
                div()
                    .ml(theme.spacing.sp_2)
                    .child(
                        Button::new(
                            "alcom-packages-add-confirm",
                            t("vpm repositories:button:add repository"),
                        )
                        .disabled(!can_confirm)
                        .on_click(on_packages_click(&weak, |packages, cx| {
                            packages.confirm_add();
                            cx.notify();
                        }))
                        .build(theme),
                    )
                    .into_any_element(),
            ],
        );
        return Some(
            Dialog::new("alcom-packages-add-entering", "")
                .open(true)
                .on_close(on_view_action(&weak, |view, cx| {
                    if let Some(screen) = view.packages.as_mut() {
                        screen.cancel_dialog();
                        cx.notify();
                    }
                }))
                .content(content.child(footer))
                .build(theme)
                .expect("an open dialog always builds"),
        );
    }
    if let Some(PackagesDialog::AddRepository(AddRepositoryDialog::Downloading)) = screen.dialog() {
        let footer = dialog_footer(
            theme,
            vec![dialog_cancel_button(theme, locales, language, &weak).into_any_element()],
        );
        let content = div().flex().flex_col().child(dialog_paragraph(
            theme,
            t("vpm repositories:dialog:downloading..."),
        ));
        return Some(simple_dialog(
            "alcom-packages-add-downloading",
            content.child(footer),
            &weak,
            theme,
        ));
    }
    if let Some(PackagesDialog::AddRepository(AddRepositoryDialog::Duplicated {
        reason,
        duplicated_name,
    })) = screen.dialog()
    {
        let duplicated_name = duplicated_name.clone();
        // The old localization of the duplicated repository's name.
        let duplicated_display_name = match duplicated_name.as_str() {
            repositories::CURATED_REPO_ID => t("vpm repositories:source:curated"),
            repositories::OFFICIAL_REPO_ID => t("vpm repositories:source:official"),
            other => other.to_string(),
        };
        let values = Values::new().var("name", duplicated_display_name);
        let message_key = repositories::duplicated_message_key(reason);
        let content = div()
            .flex()
            .flex_col()
            .child(dialog_paragraph(
                theme,
                t("vpm repositories:dialog:already added"),
            ))
            .child(rich_paragraph(
                theme,
                locales,
                language,
                message_key,
                values,
            ));
        let footer = dialog_footer(
            theme,
            vec![dialog_ok_button(theme, locales, language, &weak).into_any_element()],
        );
        return Some(simple_dialog(
            "alcom-packages-add-duplicated",
            content.child(footer),
            &weak,
            theme,
        ));
    }
    if let Some(PackagesDialog::AddRepository(AddRepositoryDialog::Confirming {
        info,
        url,
        headers,
    })) = screen.dialog()
    {
        let info_name = info.display_name.clone();
        let info_url = url.clone();
        let header_items: Vec<String> = headers
            .iter()
            .map(|(key, value)| format!("{key}: {value}"))
            .collect();
        let package_items: Vec<String> = info
            .packages
            .iter()
            .map(|package| {
                package
                    .display_name
                    .clone()
                    .unwrap_or_else(|| package.name.clone())
            })
            .collect();
        // The old `max-h-[50vh] overflow-y-auto` content body.
        let body = div()
            .id("alcom-packages-add-confirming-scroll")
            .w_full()
            .max_h(scroll_max)
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .child(rich_paragraph(
                theme,
                locales,
                language,
                "vpm repositories:dialog:name",
                Values::new().var("name", info_name),
            ))
            .child(rich_paragraph(
                theme,
                locales,
                language,
                "vpm repositories:dialog:url",
                Values::new().var("url", info_url),
            ));
        let body = if !header_items.is_empty() {
            body.child(dialog_paragraph(
                theme,
                t("vpm repositories:dialog:headers"),
            ))
            .child(bullet_list(theme, header_items))
        } else {
            body
        };
        let body = body
            .child(dialog_paragraph(
                theme,
                t("vpm repositories:dialog:packages"),
            ))
            .child(bullet_list(theme, package_items));
        let footer = dialog_footer(
            theme,
            vec![
                dialog_cancel_button(theme, locales, language, &weak).into_any_element(),
                div()
                    .ml(theme.spacing.sp_2)
                    .child(
                        Button::new(
                            "alcom-packages-add-confirm-from-info",
                            t("vpm repositories:button:add repository"),
                        )
                        .on_click(on_packages_click(&weak, |packages, cx| {
                            packages.confirm_add_from_info();
                            cx.notify();
                        }))
                        .build(theme),
                    )
                    .into_any_element(),
            ],
        );
        return Some(simple_dialog(
            "alcom-packages-add-confirming",
            body.child(footer),
            &weak,
            theme,
        ));
    }

    // The import-repositories flow.
    if let Some(PackagesDialog::Import(ImportDialog::ConfirmingList { parsed })) = screen.dialog() {
        let repository_items: Vec<String> = parsed
            .repositories
            .iter()
            .map(|repo| short_repository_description(locales, language, repo))
            .collect();
        let unparsable_items: Vec<String> = parsed.unparsable_lines.to_vec();
        // The old `max-h-[50vh] overflow-y-auto` content body.
        let body = div()
            .id("alcom-packages-import-list-scroll")
            .w_full()
            .max_h(scroll_max)
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .child(dialog_paragraph(
                theme,
                t("vpm repositories:dialog:confirm repository list"),
            ))
            .child(bullet_list(theme, repository_items));
        let body = if !unparsable_items.is_empty() {
            // The old lines keep their whitespace (`whitespace-pre`);
            // gpui has no `pre` whitespace — nowrap is the closest.
            body.child(dialog_paragraph(
                theme,
                t("vpm repositories:dialog:unparsable lines list"),
            ))
            .child(
                div().flex().flex_col().pl(theme.spacing.sp_6).children(
                    unparsable_items
                        .into_iter()
                        .map(|line| {
                            div()
                                .text_size(theme.typography.base)
                                .whitespace_nowrap()
                                .child(line)
                        })
                        .collect::<Vec<_>>(),
                ),
            )
        } else {
            body
        };
        let footer = dialog_footer(
            theme,
            vec![
                dialog_cancel_button(theme, locales, language, &weak).into_any_element(),
                Button::new(
                    "alcom-packages-import-continue",
                    t("vpm repositories:dialog:button:continue importing repositories"),
                )
                .on_click(on_packages_click(&weak, |packages, cx| {
                    packages.confirm_import_list();
                    cx.notify();
                }))
                .build(theme)
                .into_any_element(),
            ],
        );
        return Some(simple_dialog(
            "alcom-packages-import-list",
            body.child(footer),
            &weak,
            theme,
        ));
    }
    if let Some(PackagesDialog::Import(ImportDialog::Downloading { downloaded, total })) =
        screen.dialog()
    {
        let progress = Progress::new("alcom-packages-import-progress")
            .value(*downloaded as f64)
            .max((*total).max(1) as f64)
            .build(theme);
        let content = div()
            .flex()
            .flex_col()
            .child(dialog_paragraph(
                theme,
                t("vpm repositories:dialog:downloading repositories..."),
            ))
            .child(progress)
            .child(
                div()
                    .w_full()
                    .flex()
                    .justify_center()
                    .child(dialog_paragraph(
                        theme,
                        locales
                            .t(
                                language,
                                "vpm repositories:dialog:downloaded n/m",
                                &Values::new()
                                    .var("downloaded", *downloaded as i64)
                                    .var("totalCount", *total as i64),
                            )
                            .into_owned(),
                    )),
            );
        let footer = dialog_footer(
            theme,
            vec![dialog_cancel_button(theme, locales, language, &weak).into_any_element()],
        );
        return Some(simple_dialog(
            "alcom-packages-import-downloading",
            content.child(footer),
            &weak,
            theme,
        ));
    }
    if let Some(PackagesDialog::Import(ImportDialog::ConfirmingPackages { pairs, open })) =
        screen.dialog()
    {
        let open = *open;
        let mut content = div().flex().flex_col().child(dialog_paragraph(
            theme,
            t("vpm repositories:dialog:confirm packages list"),
        ));
        // The old accordion's `max-h-[50vh] overflow-y-auto w-full`.
        let mut list = div()
            .id("alcom-packages-import-packages-scroll")
            .w_full()
            .max_h(scroll_max)
            .overflow_y_scroll()
            .flex()
            .flex_col();
        for (index, (repo, download)) in pairs.iter().enumerate() {
            let error = matches!(
                download,
                TauriDownloadRepository::Duplicated { .. }
                    | TauriDownloadRepository::DownloadError { .. }
            );
            let description = short_repository_description(locales, language, repo);
            let trigger = div()
                .id(ElementId::named_usize(
                    "alcom-packages-import-accordion-trigger",
                    index,
                ))
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .py(theme.spacing.sp_2)
                .text_size(theme.typography.base)
                .cursor_pointer()
                .text_color(if error {
                    theme.colors.destructive
                } else {
                    theme.colors.foreground
                })
                .on_click(on_packages_click(&weak, move |packages, cx| {
                    if let Some(PackagesDialog::Import(ImportDialog::ConfirmingPackages {
                        open,
                        ..
                    })) = packages.dialog_mut()
                    {
                        *open = if *open == Some(index) {
                            None
                        } else {
                            Some(index)
                        };
                        cx.notify();
                    }
                }))
                .child(div().whitespace_normal().child(description))
                .child(
                    div().w(theme.spacing.sp_4).h(theme.spacing.sp_4).child(
                        svg()
                            .data(&svg_bytes(Icon::ChevronDown, theme.colors.muted_foreground))
                            .text_color(theme.colors.muted_foreground)
                            .w_full()
                            .h_full(),
                    ),
                );
            let mut item = div().flex().flex_col().child(trigger);
            if open == Some(index) {
                let body: AnyElement = match download {
                    TauriDownloadRepository::Success { value } => bullet_list(
                        theme,
                        value
                            .packages
                            .iter()
                            .map(|package| {
                                package
                                    .display_name
                                    .clone()
                                    .unwrap_or_else(|| package.name.clone())
                            })
                            .collect(),
                    )
                    .into_any_element(),
                    // The old `AccordionContent` carried the destructive
                    // color too.
                    TauriDownloadRepository::Duplicated { .. } => rich_paragraph(
                        theme,
                        locales,
                        language,
                        "vpm repositories:dialog:download error:duplicated",
                        Values::new(),
                    )
                    .text_color(theme.colors.destructive)
                    .into_any_element(),
                    TauriDownloadRepository::DownloadError { .. } => rich_paragraph(
                        theme,
                        locales,
                        language,
                        "vpm repositories:dialog:download error:download error",
                        Values::new(),
                    )
                    .text_color(theme.colors.destructive)
                    .into_any_element(),
                    TauriDownloadRepository::BadUrl => div().into_any_element(),
                };
                item = item.child(body);
            }
            list = list.child(item);
        }
        content = content.child(list);
        let footer = dialog_footer(
            theme,
            vec![
                dialog_cancel_button(theme, locales, language, &weak).into_any_element(),
                div()
                    .ml(theme.spacing.sp_2)
                    .child(
                        Button::new(
                            "alcom-packages-import-confirm-packages",
                            t("vpm repositories:button:add repositories"),
                        )
                        .on_click(on_packages_click(&weak, |packages, cx| {
                            packages.confirm_import_packages();
                            cx.notify();
                        }))
                        .build(theme),
                    )
                    .into_any_element(),
            ],
        );
        return Some(simple_dialog(
            "alcom-packages-import-packages",
            content.child(footer),
            &weak,
            theme,
        ));
    }
    if let Some(PackagesDialog::Import(ImportDialog::Adding)) = screen.dialog() {
        let content = div().flex().flex_col().child(dialog_paragraph(
            theme,
            t("vpm repositories:dialog:adding repositories..."),
        ));
        return Some(simple_dialog(
            "alcom-packages-import-adding",
            content,
            &weak,
            theme,
        ));
    }

    // The removals.
    if let Some(PackagesDialog::RemoveRepo(dialog)) = screen.dialog() {
        let display_name = dialog.display_name.clone();
        let content = div().flex().flex_col().child(rich_paragraph(
            theme,
            locales,
            language,
            "vpm repositories:dialog:confirm remove description",
            Values::new().var("name", display_name),
        ));
        let footer = dialog_footer(
            theme,
            vec![
                dialog_cancel_button(theme, locales, language, &weak).into_any_element(),
                div()
                    .ml(theme.spacing.sp_2)
                    .child(
                        Button::new(
                            "alcom-packages-remove-repo-confirm",
                            t("vpm repositories:remove repository"),
                        )
                        .on_click(on_packages_click(&weak, |packages, cx| {
                            packages.confirm_remove_repo();
                            cx.notify();
                        }))
                        .build(theme),
                    )
                    .into_any_element(),
            ],
        );
        return Some(
            Dialog::new(
                "alcom-packages-remove-repo",
                t("vpm repositories:remove repository"),
            )
            .open(true)
            .on_close(on_view_action(&weak, |view, cx| {
                if let Some(screen) = view.packages.as_mut() {
                    screen.cancel_dialog();
                    cx.notify();
                }
            }))
            .content(content.child(footer))
            .build(theme)
            .expect("an open dialog always builds"),
        );
    }
    if let Some(PackagesDialog::RemoveTemplate(dialog)) = screen.dialog() {
        let display_name = dialog.display_name.clone();
        let content = div().flex().flex_col().child(
            div()
                .text_size(theme.typography.base)
                .whitespace_normal()
                .child(
                    locales
                        .t(
                            language,
                            "templates:dialog:confirm remove template",
                            &Values::new().var("displayName", display_name),
                        )
                        .into_owned(),
                ),
        );
        let footer = dialog_footer(
            theme,
            vec![
                dialog_cancel_button(theme, locales, language, &weak).into_any_element(),
                Button::new(
                    "alcom-packages-remove-template-confirm",
                    t("general:button:delete"),
                )
                .variant(ButtonVariant::Destructive)
                .on_click(on_packages_click(&weak, |packages, cx| {
                    packages.confirm_remove_template();
                    cx.notify();
                }))
                .build(theme)
                .into_any_element(),
            ],
        );
        return Some(
            Dialog::new(
                "alcom-packages-remove-template",
                t("templates:dialog:remove template"),
            )
            .open(true)
            .on_close(on_view_action(&weak, |view, cx| {
                if let Some(screen) = view.packages.as_mut() {
                    screen.cancel_dialog();
                    cx.notify();
                }
            }))
            .content(content.child(footer))
            .build(theme)
            .expect("an open dialog always builds"),
        );
    }
    if let Some(PackagesDialog::RemoveUserPackage(dialog)) = screen.dialog() {
        let display_name = dialog.display_name.clone();
        let path = dialog.path.clone();
        let content = div().flex().flex_col().child(rich_paragraph(
            theme,
            locales,
            language,
            user_packages::REMOVE_BODY_KEY,
            Values::new().var("name", display_name).var("path", path),
        ));
        let footer = dialog_footer(
            theme,
            vec![
                dialog_cancel_button(theme, locales, language, &weak).into_any_element(),
                div()
                    .ml(theme.spacing.sp_2)
                    .child(
                        Button::new(
                            "alcom-packages-remove-user-package-confirm",
                            t(user_packages::REMOVE_BUTTON_KEY),
                        )
                        .on_click(on_packages_click(&weak, |packages, cx| {
                            packages.confirm_remove_user_package();
                            cx.notify();
                        }))
                        .build(theme),
                    )
                    .into_any_element(),
            ],
        );
        return Some(
            Dialog::new(
                "alcom-packages-remove-user-package",
                t(user_packages::REMOVE_TITLE_KEY),
            )
            .open(true)
            .on_close(on_view_action(&weak, |view, cx| {
                if let Some(screen) = view.packages.as_mut() {
                    screen.cancel_dialog();
                    cx.notify();
                }
            }))
            .content(content.child(footer))
            .build(theme)
            .expect("an open dialog always builds"),
        );
    }

    // The template import's override dialog.
    if let Some(PackagesDialog::ImportOverride(dialog)) = screen.dialog() {
        let duplicates = dialog.duplicates.clone();
        let checked = dialog.checked.clone();
        // The old `dateToString` renders local time; the port's
        // `date_string` is UTC (documented deviation — the dialog is
        // outside the geometry gate).
        let date_format = |timestamp: Option<jiff::Timestamp>| -> String {
            match timestamp {
                Some(timestamp) => {
                    let nanos = i64::from(timestamp.subsec_nanosecond());
                    let millis =
                        timestamp.as_second().saturating_mul(1000) + nanos.div_euclid(1_000_000);
                    date_string(millis)
                }
                None => t(templates::UNKNOWN_DATE_KEY),
            }
        };
        let mut list = div().flex().flex_col();
        for (index, duplicate) in duplicates.iter().enumerate() {
            let row = templates::override_row(duplicate, date_format);
            let is_checked = checked.contains(&index);
            let name = locales
                .t(language, row.name_key, &values_from(&row.values))
                .into_owned();
            let info = locales
                .t(
                    language,
                    "templates:dialog:confirm update information",
                    &values_from(&row.info_values),
                )
                .into_owned();
            let mut checkbox =
                Checkbox::new(format!("alcom-packages-override-{index}"), is_checked);
            checkbox = checkbox.on_change(on_view_open_change(&weak, move |_checked, view, cx| {
                if let Some(screen) = view.packages.as_mut() {
                    screen.toggle_override(index);
                    cx.notify();
                }
            }));
            list = list.child(
                div()
                    .id(ElementId::named_usize("alcom-packages-override-row", index))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(theme.spacing.sp_2)
                    .child(checkbox.build(theme))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_size(theme.typography.base)
                                    .whitespace_normal()
                                    .child(name),
                            )
                            .child(
                                div()
                                    .text_size(theme.typography.base)
                                    .whitespace_normal()
                                    .child(info),
                            ),
                    ),
            );
        }
        let content = div()
            .flex()
            .flex_col()
            .gap(theme.spacing.sp_2)
            .child(rich_paragraph(
                theme,
                locales,
                language,
                "templates:dialog:confirm update templates",
                Values::new(),
            ))
            .child(list);
        let footer = dialog_footer(
            theme,
            vec![
                div()
                    .ml(theme.spacing.sp_2)
                    .child(
                        Button::new(
                            "alcom-packages-override-confirm",
                            locales
                                .t(
                                    language,
                                    "templates:dialog:button:override templates",
                                    &Values::new().count(checked.len() as i64),
                                )
                                .into_owned(),
                        )
                        .on_click(on_packages_click(&weak, |packages, cx| {
                            packages.confirm_import_override();
                            cx.notify();
                        }))
                        .build(theme),
                    )
                    .into_any_element(),
            ],
        );
        return Some(
            Dialog::new("alcom-packages-override", t("templates:dialog:duplicated"))
                .open(true)
                .on_close(on_view_action(&weak, |view, cx| {
                    if let Some(screen) = view.packages.as_mut() {
                        screen.cancel_dialog();
                        cx.notify();
                    }
                }))
                .content(content.child(footer))
                .build(theme)
                .expect("an open dialog always builds"),
        );
    }

    None
}

/// Builds the `Values` from a `(name, value)` list.
fn values_from(values: &[(&'static str, String)]) -> Values {
    let mut result = Values::new();
    for (name, value) in values {
        result.insert(name, value.as_str());
    }
    result
}

/// A title-less dialog panel (the old dialogs without a `DialogTitle`).
fn simple_dialog(
    name: &'static str,
    content: impl IntoElement,
    weak: &WeakEntity<ProjectsView>,
    theme: &Theme,
) -> Stateful<Div> {
    Dialog::new(name, "")
        .open(true)
        .on_close(on_view_action(weak, |view, cx| {
            if let Some(screen) = view.packages.as_mut() {
                screen.cancel_dialog();
                cx.notify();
            }
        }))
        .content(content)
        .build(theme)
        .expect("an open dialog always builds")
}

/// The old `<p className="font-normal">` dialog paragraph.
fn dialog_paragraph(theme: &Theme, text: String) -> Div {
    div()
        .text_size(theme.typography.base)
        .whitespace_normal()
        .child(text)
}

/// A markup-bearing locale string as a dialog paragraph (the old
/// `<b>`-bearing `tc` strings render through the rich renderer).
fn rich_paragraph(
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    key: &'static str,
    values: Values,
) -> Div {
    let colors = &theme.colors;
    let style = RichStyle {
        base_color: colors.foreground.into(),
        chip_background: colors.secondary.into(),
        chip_foreground: colors.secondary_foreground.into(),
        ..Default::default()
    };
    let (text, runs) = style.styled_parts(&locales.translate_rich(language, key, &values));
    div()
        .text_size(theme.typography.base)
        .whitespace_normal()
        .child(gpui::StyledText::new(text).with_runs(runs))
}

/// A destructive hint paragraph (the old `text-destructive` header
/// hints).
fn dialog_hint(theme: &Theme, text: String) -> Div {
    div()
        .text_size(theme.typography.base)
        .whitespace_normal()
        .text_color(theme.colors.destructive)
        .child(text)
}

/// The old `DialogFooter`: `flex flex-col-reverse gap-2 sm:flex-row
/// sm:justify-end` — the desktop row, right-aligned, 8px gap.
fn dialog_footer(theme: &Theme, children: Vec<AnyElement>) -> Div {
    let spacing = &theme.spacing;
    div()
        .flex()
        .flex_row()
        .justify_end()
        .gap(spacing.sp_2)
        .children(children)
}

/// The footer's cancel button (the old plain `Button`).
fn dialog_cancel_button(
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    weak: &WeakEntity<ProjectsView>,
) -> Stateful<Div> {
    let label = locales
        .t(language, "general:button:cancel", &Values::new())
        .into_owned();
    Button::new("alcom-packages-dialog-cancel", label)
        .on_click(on_packages_click(weak, |packages, cx| {
            packages.cancel_dialog();
            cx.notify();
        }))
        .build(theme)
}

/// The duplicated dialog's OK button.
fn dialog_ok_button(
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    weak: &WeakEntity<ProjectsView>,
) -> Stateful<Div> {
    let label = locales
        .t(language, "general:button:ok", &Values::new())
        .into_owned();
    Button::new("alcom-packages-dialog-ok", label)
        .on_click(on_packages_click(weak, |packages, cx| {
            packages.cancel_dialog();
            cx.notify();
        }))
        .build(theme)
}

/// The add dialog's headers disclosure: the old `<details><summary
/// className="font-bold">` (a chevron stands in for the native marker —
/// documented approximation).
fn add_headers_disclosure(
    theme: &Theme,
    label: &str,
    open: bool,
    weak: &WeakEntity<ProjectsView>,
) -> Stateful<Div> {
    let colors = &theme.colors;
    let spacing = &theme.spacing;
    let icon = if open {
        Icon::ChevronDown
    } else {
        Icon::ChevronRight
    };
    div()
        .id("alcom-packages-add-headers-disclosure")
        .flex()
        .items_center()
        .gap(spacing.sp_1)
        .cursor_pointer()
        .on_click(on_packages_click(weak, |packages, cx| {
            if let Some(PackagesDialog::AddRepository(AddRepositoryDialog::Entering {
                headers_open,
                ..
            })) = packages.dialog_mut()
            {
                *headers_open = !*headers_open;
                cx.notify();
            }
        }))
        .child(
            div().w(spacing.sp_4).h(spacing.sp_4).child(
                svg()
                    .data(&svg_bytes(icon, colors.card_foreground))
                    .text_color(colors.card_foreground)
                    .w_full()
                    .h_full(),
            ),
        )
        .child(
            div()
                .text_size(theme.typography.base)
                .font_weight(FontWeight::BOLD)
                .child(label.to_string()),
        )
}

/// The add dialog's header table: the `bg-background` header row and the
/// rows (the old list's `reorderable: false` — the rows only grow and
/// shrink), inside the old `max-h-[50vh] overflow-y-auto` body.
fn add_headers_table(
    theme: &Theme,
    rows: &[HeaderRow],
    scroll_max: gpui::Pixels,
    header_fhs: &[gpui::FocusHandle],
    entity: &Entity<ProjectsView>,
    weak: &WeakEntity<ProjectsView>,
    t: &dyn Fn(&'static str) -> String,
) -> Stateful<Div> {
    let spacing = &theme.spacing;
    let theme_owned = *theme;
    let mut table = div()
        .id("alcom-packages-add-headers-table")
        .w_full()
        .max_h(scroll_max)
        .overflow_y_scroll()
        .flex()
        .flex_col();

    // The old header row: three `bg-background` cells.
    let header = div()
        .flex()
        .flex_row()
        .w_full()
        .bg(theme.colors.background)
        .child(
            div()
                .flex_1()
                .text_size(theme.typography.base)
                .child(t("vpm repositories:dialog:header name")),
        )
        .child(
            div()
                .flex_1()
                .text_size(theme.typography.base)
                .child(t("vpm repositories:dialog:header value")),
        )
        .child(div().w(spacing.h_9));
    table = table.child(header);

    for (index, row) in rows.iter().enumerate() {
        let name_fh = header_fhs[super::header_fh_index(index, false)].clone();
        let value_fh = header_fhs[super::header_fh_index(index, true)].clone();
        let name_id: SharedString = format!("alcom-packages-add-header-name-{index}").into();
        let value_id: SharedString = format!("alcom-packages-add-header-value-{index}").into();
        let name_input = Input::new(name_id, row.name.clone())
            .focus_handle(&name_fh)
            .build(&theme_owned);
        let value_input = Input::new(value_id, row.value.clone())
            .focus_handle(&value_fh)
            .build(&theme_owned);

        // The row's add/remove cell (the old `w-1` td with the
        // `ml-1.5` button row).
        let mut actions = div().flex().flex_row().ml(spacing.sp_1_5).items_center();
        let add = Button::icon_only(ElementId::named_usize(
            "alcom-packages-add-header-add",
            index,
        ))
        .variant(ButtonVariant::Ghost)
        .size(ButtonSize::Icon)
        .icon(ButtonIcon::new(
            svg_bytes(Icon::CirclePlus, ADD_BUTTON_GREEN),
            px(20.0),
            ADD_BUTTON_GREEN,
        ))
        .on_click(on_packages_click(weak, move |packages, cx| {
            if let Some(PackagesDialog::AddRepository(AddRepositoryDialog::Entering {
                rows, ..
            })) = packages.dialog_mut()
            {
                rows.insert(index + 1, HeaderRow::default());
                cx.notify();
            }
        }))
        .build(&theme_owned);
        let remove = Button::icon_only(ElementId::named_usize(
            "alcom-packages-add-header-remove",
            index,
        ))
        .variant(ButtonVariant::Ghost)
        .size(ButtonSize::Icon)
        .icon(ButtonIcon::new(
            svg_bytes(Icon::CircleMinus, REMOVE_BUTTON_RED),
            px(20.0),
            REMOVE_BUTTON_RED,
        ))
        .on_click(on_packages_click(weak, move |packages, cx| {
            if let Some(PackagesDialog::AddRepository(AddRepositoryDialog::Entering {
                rows, ..
            })) = packages.dialog_mut()
            {
                // The old list's `allowEmpty: false`: removing
                // the last row resets it instead.
                if rows.len() > 1 {
                    rows.remove(index);
                } else if let Some(row) = rows.first_mut() {
                    *row = HeaderRow::default();
                }
                cx.notify();
            }
        }))
        .build(&theme_owned);
        actions = actions.child(add).child(remove);

        table = table.child(
            div()
                .id(ElementId::named_usize(
                    "alcom-packages-add-header-row",
                    index,
                ))
                .flex()
                .flex_row()
                .w_full()
                .items_center()
                .child(
                    div()
                        .flex_1()
                        .child(FocusedFieldElement::<ProjectsView>::new(
                            name_fh,
                            entity.clone(),
                            div().child(name_input),
                        )),
                )
                .child(
                    div()
                        .flex_1()
                        .child(FocusedFieldElement::<ProjectsView>::new(
                            value_fh,
                            entity.clone(),
                            div().child(value_input),
                        )),
                )
                .child(actions),
        );
    }
    table
}

/// The old `shortRepositoryDescription`: the URL, or the
/// repository-with-headers string.
fn short_repository_description(
    locales: &LocaleSet,
    language: Language,
    repo: &TauriRepositoryDescriptor,
) -> String {
    match repositories::repository_list_entry(repo) {
        repositories::RepositoryListEntry::Url(url) => url,
        repositories::RepositoryListEntry::WithHeaders(url) => locales
            .t(
                language,
                "vpm repositories:dialog:repository with headers",
                &Values::new().var("repoUrl", url),
            )
            .into_owned(),
    }
}

// ---------------------------------------------------------------------------
// Menus
// ---------------------------------------------------------------------------

/// The anchored menus: the tab split's chevron menu and the template
/// row's ellipsis menu.
pub fn menus(
    screen: &mut PackagesScreen,
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    cx: &mut Context<ProjectsView>,
) -> Vec<Stateful<Div>> {
    let mut menus = Vec::new();
    let weak = cx.entity().downgrade();
    let t = |key: &'static str| locales.t(language, key, &Values::new()).into_owned();

    // The tab split's chevron menu.
    if screen.chevron_menu_at.is_some() {
        screen.chevron_menu_handles.clear();
        let mut items: Vec<MenuItem> = Vec::new();
        match screen.tab() {
            PackagesTab::Repositories => {
                items.push(
                    MenuItem::new(t("vpm repositories:button:import repositories")).on_select(
                        on_view_action(&weak, |view, cx| {
                            if let Some(screen) = view.packages.as_mut() {
                                screen.start_import();
                                cx.notify();
                            }
                        }),
                    ),
                );
                screen.chevron_menu_handles.push(cx.focus_handle());
                items.push(
                    MenuItem::new(t("vpm repositories:button:export repositories")).on_select(
                        on_view_action(&weak, |view, cx| {
                            if let Some(screen) = view.packages.as_mut() {
                                screen.start_export_repositories();
                                cx.notify();
                            }
                        }),
                    ),
                );
                screen.chevron_menu_handles.push(cx.focus_handle());
            }
            PackagesTab::Templates => {
                items.push(
                    MenuItem::new(t("templates:button:import template")).on_select(on_view_action(
                        &weak,
                        |view, cx| {
                            if let Some(screen) = view.packages.as_mut() {
                                screen.start_import_templates();
                                cx.notify();
                            }
                        },
                    )),
                );
                screen.chevron_menu_handles.push(cx.focus_handle());
            }
            PackagesTab::UserPackages => {}
        }
        if !items.is_empty() {
            let handles = screen.chevron_menu_handles.clone();
            let menu = ContextMenu::new("alcom-packages-chevron", items, &handles)
                .open_at(screen.chevron_menu_at)
                .on_open_change(on_view_open_change(&weak, |open, view, cx| {
                    if !open && let Some(screen) = view.packages.as_mut() {
                        screen.chevron_menu_at = None;
                        cx.notify();
                    }
                }));
            menus.push(menu.build(theme));
        }
    }

    // The template row's ellipsis menu.
    if let Some((template_id, position)) = screen.row_menu_at.clone() {
        let Some(creation) = screen.creation_load_state().data() else {
            screen.row_menu_at = None;
            return menus;
        };
        let Some(template) = creation.templates().iter().find(|t| t.id == template_id) else {
            screen.row_menu_at = None;
            return menus;
        };
        let category = templates::template_category(&template.id);
        let has_unitypackage = template.has_unitypackage;
        // Owned copies so the `screen` borrow behind `creation` ends
        // before the menu handles are rebuilt.
        let source_path = template.source_path.clone();
        let id = template.id.clone();
        screen.row_menu_handles.clear();
        let mut items: Vec<MenuItem> = Vec::new();
        for item in templates::template_menu_items(category) {
            let id = id.clone();
            let source_path = source_path.clone();
            let menu_item = match item {
                templates::TemplateMenuItem::Edit => MenuItem::new(t(
                    "templates:menuitem:edit template",
                ))
                .on_select(on_view_action(&weak, move |view, _cx| {
                    if let Some(screen) = view.packages.as_mut() {
                        screen.template_editor_seam("edit", &id);
                    }
                })),
                templates::TemplateMenuItem::Duplicate => MenuItem::new(t(
                    "templates:menuitem:duplicate template",
                ))
                .on_select(on_view_action(&weak, move |view, _cx| {
                    if let Some(screen) = view.packages.as_mut() {
                        screen.template_editor_seam("duplicate", &id);
                    }
                })),
                templates::TemplateMenuItem::Export => {
                    let export = MenuItem::new(t("templates:menuitem:export template"));
                    if templates::export_disabled(has_unitypackage) {
                        export
                    } else {
                        export.on_select(on_view_action(&weak, move |view, cx| {
                            if let Some(screen) = view.packages.as_mut() {
                                screen.start_export_template(id.clone());
                                cx.notify();
                            }
                        }))
                    }
                }
                templates::TemplateMenuItem::OpenVcc => MenuItem::new(t(
                    "templates:menuitem:open vcc template",
                ))
                .on_select(on_view_action(&weak, move |view, cx| {
                    if let Some(screen) = view.packages.as_mut() {
                        screen.open_template_directory(source_path.as_deref());
                        cx.notify();
                    }
                })),
            };
            items.push(menu_item);
            screen.row_menu_handles.push(cx.focus_handle());
        }
        if !items.is_empty() {
            let handles = screen.row_menu_handles.clone();
            let menu = ContextMenu::new("alcom-packages-row-menu", items, &handles)
                .open_at(Some(position))
                .on_open_change(on_view_open_change(&weak, |_open, view, cx| {
                    if let Some(screen) = view.packages.as_mut() {
                        screen.row_menu_at = None;
                        cx.notify();
                    }
                }));
            menus.push(menu.build(theme));
        }
    }

    menus
}
