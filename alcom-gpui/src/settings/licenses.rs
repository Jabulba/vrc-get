/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! The licenses child route (ticket #016): the old
//! `vrc-get-gui/app/_main/settings/licenses/index.tsx` — the intro card and
//! one card per license over the settings page's scroll viewport. The old
//! page carries no nav bar; its copy is the shipping UI's literal English
//! (the licenses payload is not localized).

use std::rc::Rc;
use std::sync::LazyLock;

use crate::i18n::RichStyle;
use crate::settings::render;
use crate::theme::Theme;
use crate::widgets::tinted_shadow;
use gpui::{Div, InteractiveElement, ParentElement, StatefulInteractiveElement, Styled, div, px};

#[derive(serde::Deserialize)]
pub(crate) struct License {
    pub(crate) name: String,
    pub(crate) text: String,
    pub(crate) packages: Vec<Package>,
}

/// One package a license covers.
#[derive(serde::Deserialize)]
pub(crate) struct Package {
    pub(crate) name: String,
    pub(crate) version: String,
    pub(crate) url: String,
}

/// The bundled payload: the same JSON the old build plugin inlines
/// (`scripts/vite-build-license-json.ts`).
static LICENSES: LazyLock<Vec<License>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("licenses-data.json"))
        .expect("the bundled licenses payload parses")
});

pub(crate) fn licenses() -> &'static [License] {
    &LICENSES
}

/// The licenses page: the scroll viewport over the intro card and one card
/// per license. `on_open_url` opens a package's URL in the system browser
/// (the old `utilOpenUrl`).
pub fn page(theme: &Theme, on_open_url: Rc<dyn Fn(&str)>) -> Div {
    let spacing = &theme.spacing;
    let mut column = div().flex().flex_col().w_full().gap(spacing.sp_3);
    column = column.child(
        render::settings_card(theme)
            .child(
                div()
                    .text_size(theme.typography.base)
                    .child("This project is built on top of many open-source projects.".to_string())
                    .child(
                        "Here are the licenses of the projects used in this project:".to_string(),
                    ),
            )
            .build(theme),
    );
    for license in licenses() {
        let mut card = render::settings_card(theme).child(
            div()
                .text_size(theme.typography.lg)
                .child(license.name.clone()),
        );
        card = card.child(
            div()
                .text_size(theme.typography.base)
                .child("Used by:".to_string()),
        );
        let mut list = div().ml(spacing.sp_2).flex().flex_col();
        for package in &license.packages {
            let url = package.url.clone();
            let on_open_url = on_open_url.clone();
            list = list.child({
                let mut item = div()
                    .cursor_pointer()
                    .text_size(theme.typography.base)
                    .child(format!("{} ({})", package.name, package.version));
                item.interactivity().on_click(move |_event, _window, _app| {
                    on_open_url(&url);
                });
                item
            });
        }
        card = card.child(list);
        // The old `ScrollableCard max-h-52` over the mono license text: the
        // Card chrome (`rounded-xl border bg-card shadow-xs`) with
        // `pl-2.5 pt-2.5 overflow-hidden flex`, over the `ScrollArea`
        // viewport (its `pb-2.5` content spacer included).
        card = card.child(
            div()
                .rounded(theme.radii.lg)
                .border(spacing.h_px)
                .border_color(theme.colors.border)
                .bg(theme.colors.card)
                .shadow(vec![tinted_shadow(
                    &theme.shadows.xs,
                    theme.colors.derived_shadow_xs,
                    1.0,
                )])
                .pl(spacing.sp_2_5)
                .pt(spacing.sp_2_5)
                .overflow_hidden()
                .flex()
                .max_h(px(208.0))
                .child(
                    div()
                        .id("alcom-licenses-scroll")
                        .flex_1()
                        .overflow_y_scroll()
                        .child(
                            div()
                                .text_size(theme.typography.base)
                                .font_family(RichStyle::default().mono_family)
                                .child(gpui::StyledText::new(license.text.clone())),
                        )
                        .child(div().h(spacing.sp_2_5)),
                ),
        );
        column = column.child(card.build(theme));
    }
    render::scroll_viewport(theme, column)
}
