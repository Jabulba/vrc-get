/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! The app shell's navigation sidebar — the old UI's `SideBar.tsx`: a
//! `shadow-xl shadow-primary/5` card on the left edge holding the four nav
//! entries (projects/resources/settings/logs), a flexible spacer, and the
//! version button at the bottom.
//!
//! Navigation itself belongs to ticket #013 (the router); the entries here
//! render their old resting state. Ticket #016 wires the settings entry: the
//! active key comes from the router and the settings click opens the
//! settings screen; resources and logs stay inert.

use crate::i18n::{Language, LocaleSet, Values};
use crate::projects::icons::{Icon, svg_bytes};
use crate::theme::Theme;
use crate::widgets::button::ghost_hover_bg;
use gpui::{
    App, BoxShadow, Div, ElementId, FontWeight, InteractiveElement, ParentElement, Styled, Window,
    div, point, px, svg,
};
use std::rc::Rc;

/// One sidebar navigation entry: its icon, the locale key of its label, and
/// whether it is the screen the user is on.
struct NavItem {
    icon: Icon,
    key: &'static str,
}

/// The nav entries in the old UI's order; projects is the active screen.
const NAV_ITEMS: [NavItem; 4] = [
    NavItem {
        icon: Icon::List,
        key: "projects",
    },
    NavItem {
        icon: Icon::Package,
        key: "resources",
    },
    NavItem {
        icon: Icon::Settings,
        key: "settings",
    },
    NavItem {
        icon: Icon::AlignLeft,
        key: "logs",
    },
];

/// The `shadow-xl shadow-primary/5` of the old sidebar card: two primary
/// tints at 5% — the 20/25/−5 outer and the 8/10/−6 inner.
fn sidebar_shadow(theme: &Theme) -> Vec<BoxShadow> {
    let color = theme.colors.primary.opacity(0.05);
    vec![
        BoxShadow {
            color: color.into(),
            offset: point(px(0.0), px(20.0)),
            blur_radius: px(25.0),
            spread_radius: px(-5.0),
            inset: false,
        },
        BoxShadow {
            color: color.into(),
            offset: point(px(0.0), px(8.0)),
            blur_radius: px(10.0),
            spread_radius: px(-6.0),
            inset: false,
        },
    ]
}

/// The nav button's tint variant: the ghost default (nav entries, version
/// button) or the update chip's info tint (SideBar.tsx:121).
enum NavTint {
    Ghost,
    Info,
}

/// One ghost nav button: `h-9 px-2 gap-2` with the icon in a 20px box under
/// a 4px margin (the old `size-5 m-1` wrapper), then the 14px medium label.
///
/// Compact (SideBar.tsx:331-347): `compact:size-10` makes it a 40×40
/// square, `compact:justify-center` centers the content, and the label
/// (`compact:hidden`) disappears — icon-only. `compact_icon` replaces the
/// icon under compact (the version button's `showIconOnlyWhenCompact`:
/// the Info icon shows only in compact, SideBar.tsx:127-133). The old
/// `compact:px-` is a no-op typo — `px-2` stays in both densities.
///
/// The tint variant (the update chip, SideBar.tsx:121): [`NavTint::Info`]
/// paints the chip's `bg-info/20 hover:bg-info/30` resting/hover
/// backgrounds and `[&_svg]:text-info` icon; [`NavTint::Ghost`] keeps the
/// shared ghost tokens.
fn nav_button(
    theme: &Theme,
    icon: Option<Icon>,
    compact_icon: Option<Icon>,
    label: Div,
    tint: NavTint,
) -> Div {
    let colors = &theme.colors;
    let spacing = &theme.spacing;
    let compact = theme.compact;
    let icon = if compact { compact_icon.or(icon) } else { icon };
    let icon_color = match tint {
        NavTint::Ghost => colors.accent_foreground,
        NavTint::Info => colors.info,
    };
    let mut button = div()
        .px(spacing.sp_2)
        .gap(spacing.sp_2)
        .flex()
        .items_center()
        .cursor_pointer()
        // The old ghost buttons carry `rounded-md`; the active entry's
        // border box is rounded too.
        .rounded(theme.radii.md)
        .text_size(theme.typography.sm)
        .font_weight(FontWeight::MEDIUM)
        .text_color(colors.accent_foreground);
    // The tinted chip variant (SideBar.tsx:121): `bg-info/20
    // hover:bg-info/30 dark:hover:bg-info/30`; the ghost default keeps
    // the shared hover token.
    match tint {
        NavTint::Ghost => button = button.hover(|style| style.bg(ghost_hover_bg(theme))),
        NavTint::Info => {
            button = button
                .bg(colors.info.opacity(0.2))
                .hover(|style| style.bg(colors.info.opacity(0.3)));
        }
    }
    if compact {
        button = button.size(spacing.h_10).justify_center();
    } else {
        button = button.h(spacing.h_9).justify_start();
    }
    if let Some(icon) = icon {
        button = button.child(
            div().m(spacing.sp_1).w(spacing.sp_5).h(spacing.sp_5).child(
                svg()
                    .data(&svg_bytes(icon, icon_color))
                    .text_color(icon_color)
                    .w_full()
                    .h_full(),
            ),
        );
    }
    if !compact {
        // The old label span is `compact:hidden` — dropped from the tree
        // instead (same paint).
        button = button.child(label);
    }
    button
}

/// The nav click callbacks (the sidebar's projects, settings, resources,
/// and logs entries).
type NavClick = Rc<dyn Fn(&mut Window, &mut App)>;
/// The sidebar card: `p-3 ml-3 my-3 rounded-xl border bg-card` with the
/// primary-tinted `shadow-xl`, holding the nav entries, the spacer, the
/// update chip (only when an update state exists, SideBar.tsx:118-125),
/// and the version button (`v{version}`, 14px medium accent-foreground).
/// Compact (SideBar.tsx:101): `compact:p-2 compact:ml-2 compact:my-2`.
#[allow(clippy::too_many_arguments)]
pub fn sidebar(
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    app_version: &str,
    active_key: &str,
    on_projects: Option<NavClick>,
    on_settings: Option<NavClick>,
    on_packages: Option<NavClick>,
    on_logs: Option<NavClick>,
    // The update chip's data (the old query's `availableUpdate.data`):
    // `Some(latest_version)` renders the chip, `None` omits it.
    available_update: Option<&str>,
    on_update: Option<NavClick>,
) -> Div {
    let colors = &theme.colors;
    let spacing = &theme.spacing;
    let radii = &theme.radii;

    let mut inner = div().flex().flex_col().gap(spacing.sp_1).flex_1();
    if !theme.compact {
        // The old `min-w-40` (10rem) has no spacing token; compact
        // (`min-w-0`, SideBar.tsx:104) drops it.
        inner = inner.min_w(px(160.0));
    }
    for item in NAV_ITEMS {
        let label = div().child(locales.t(language, item.key, &Values::new()).into_owned());
        let button = nav_button(theme, Some(item.icon), None, label, NavTint::Ghost);
        let mut button = if item.key == active_key {
            button
                .bg(colors.secondary)
                .border(spacing.h_px)
                .border_color(colors.primary)
        } else {
            button
        };
        // gpui registers click listeners only for elements carrying an
        // id (the div paint gate: the element state needs a global
        // element id) — without one the hover styling still paints but
        // every click is silently dropped (the F1 regression).
        button.interactivity().element_id = Some(ElementId::Name(
            format!("alcom-sidebar-nav-{}", item.key).into(),
        ));
        if item.key == "projects"
            && let Some(on_projects) = on_projects.clone()
        {
            button
                .interactivity()
                .on_click(move |_, window, app| on_projects(window, app));
        }
        if item.key == "settings"
            && let Some(on_settings) = on_settings.clone()
        {
            button
                .interactivity()
                .on_click(move |_, window, app| on_settings(window, app));
        }
        if item.key == "resources"
            && let Some(on_packages) = on_packages.clone()
        {
            button
                .interactivity()
                .on_click(move |_, window, app| on_packages(window, app));
        }
        if item.key == "logs"
            && let Some(on_logs) = on_logs.clone()
        {
            button
                .interactivity()
                .on_click(move |_, window, app| on_logs(window, app));
        }
        inner = inner.child(button);
    }

    // The old `{isDev && <DevMenu />}` slot is empty outside dev builds.
    inner = inner.child(div().flex_1());

    // The old update chip (`availableUpdate.data != null &&`,
    // SideBar.tsx:118-125): the same ghost nav button with the info tint
    // — `bg-info/20 hover:bg-info/30 dark:hover:bg-info/30` — and
    // `[&_svg]:text-info` on the icon; the label keeps the ghost resting
    // color. Renders only when an update state exists; for this build
    // that is the manual check's outcome (the mount-time query is the
    // old UI's DEV-gated one).
    if available_update.is_some() {
        let label = div().child(
            locales
                .t(language, "sidebar:update alcom", &Values::new())
                .into_owned(),
        );
        let mut button = nav_button(theme, Some(Icon::CircleArrowUp), None, label, NavTint::Info);
        // gpui registers click listeners only for elements carrying an id
        // (the same gate the nav entries above document).
        button.interactivity().element_id = Some(ElementId::Name("alcom-sidebar-update".into()));
        if let Some(on_update) = on_update.clone() {
            button
                .interactivity()
                .on_click(move |_, window, app| on_update(window, app));
        }
        inner = inner.child(button);
    }

    let version_label = div().child(format!("v{app_version}"));
    // The version button: `showIconOnlyWhenCompact` (SideBar.tsx:127-133) —
    // the Info icon replaces the label under compact.
    inner = inner.child(nav_button(
        theme,
        None,
        Some(Icon::Info),
        version_label,
        NavTint::Ghost,
    ));

    // The old card: `p-3 ml-3 my-3 ... compact:p-2 compact:ml-2
    // compact:my-2` (SideBar.tsx:101) — all three share one token per
    // density.
    let margin = if theme.compact {
        spacing.sp_2
    } else {
        spacing.sp_3
    };
    div()
        .ml(margin)
        .my(margin)
        .p(margin)
        .rounded(radii.lg)
        .border(spacing.h_px)
        .border_color(colors.border)
        .bg(colors.card)
        .text_color(colors.card_foreground)
        .shadow(sidebar_shadow(theme))
        .flex()
        .flex_col()
        .flex_shrink_0()
        .child(inner)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{AppContext, IntoElement, Modifiers, Render, TestAppContext, VisualTestContext, px};
    use std::cell::RefCell;

    /// Sidebar test host: the sidebar over the page background; the four
    /// nav callbacks record the entries they fire.
    struct SidebarHost {
        theme: &'static Theme,
        locales: std::sync::Arc<LocaleSet>,
        clicked: Rc<RefCell<Vec<&'static str>>>,
    }

    impl SidebarHost {
        fn new(theme: &'static Theme, _cx: &mut gpui::Context<Self>) -> Self {
            Self {
                theme,
                locales: std::sync::Arc::new(LocaleSet::embedded().unwrap()),
                clicked: Rc::new(RefCell::new(Vec::new())),
            }
        }
    }

    impl Render for SidebarHost {
        fn render(
            &mut self,
            _window: &mut Window,
            _cx: &mut gpui::Context<Self>,
        ) -> impl IntoElement {
            let clicked = Rc::clone(&self.clicked);
            let locales = self.locales.clone();
            div().size_full().bg(gpui::rgb(0x2094f3)).child(
                // `active_key` stays empty so no entry carries the active
                // border: every entry keeps the uniform 36px height and
                // the click geometry below holds exactly.
                sidebar(
                    self.theme,
                    &locales,
                    Language::En,
                    "0.0.0-test",
                    "",
                    Some(Rc::new({
                        let clicked = Rc::clone(&clicked);
                        move |_: &mut Window, _: &mut App| clicked.borrow_mut().push("projects")
                    })),
                    Some(Rc::new({
                        let clicked = Rc::clone(&clicked);
                        move |_: &mut Window, _: &mut App| clicked.borrow_mut().push("settings")
                    })),
                    Some(Rc::new({
                        let clicked = Rc::clone(&clicked);
                        move |_: &mut Window, _: &mut App| clicked.borrow_mut().push("resources")
                    })),
                    Some(Rc::new({
                        let clicked = Rc::clone(&clicked);
                        move |_: &mut Window, _: &mut App| clicked.borrow_mut().push("logs")
                    })),
                    None,
                    None,
                ),
            )
        }
    }

    /// The F1 regression: gpui registers click listeners only for
    /// elements carrying an id (the div paint gate), so every nav entry
    /// must have one — without it the hover styling still paints but
    /// every click is silently dropped. All four entries dispatch.
    #[gpui::test]
    async fn nav_entries_dispatch_clicks(cx: &mut TestAppContext) {
        let window = cx.add_window(|_, cx| SidebarHost::new(Theme::light(), cx));
        cx.run_until_parked();
        let mut cx = VisualTestContext::from_window(*window, cx);

        // The card: `ml-3 my-3 p-3` + 1px border → the inner column
        // starts at (25, 25); the entries are h-9 (36px) with a 4px gap
        // (sp-1), so entry i's interior covers y = 25 + 40i .. 61 + 40i.
        let entries = ["projects", "resources", "settings", "logs"];
        for (index, entry) in entries.into_iter().enumerate() {
            cx.simulate_click(
                point(px(30.0), px(43.0 + 40.0 * index as f32)),
                Modifiers::default(),
            );
            cx.run_until_parked();
            let expected: Vec<&'static str> = entries[..=index].to_vec();
            assert_eq!(
                cx.read_window(&window, |entity, cx| entity
                    .read(cx)
                    .clicked
                    .borrow()
                    .clone())
                    .unwrap(),
                expected,
                "clicking the {entry} entry must fire its callback"
            );
        }
    }
}
