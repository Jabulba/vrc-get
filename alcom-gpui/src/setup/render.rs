/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! The setup wizard's render (ticket #018): the old `SetupPageBase`
//! (`app/_setup/setup/-setup-page-base.tsx`) — the centered `w-120`/`w-96`
//! card with the optional `w-48` StepCard beside it — plus the six page
//! bodies and the finish body.
//!
//! Layout contracts come from the old markup: the column is
//! `flex flex-col grow gap-3` over the header (`h1.text-center`, the
//! browser heading size at inherited weight), the `pb-4`/`pb-3` spacers,
//! the page body's fragment children, a `grow` spacer, and the
//! `CardFooter` override (`p-0 pt-3 items-end flex-row gap-2
//! justify-end`). The card is `min-w-[50vw] min-h-[max(50dvh,20rem)]`
//! (`compact:` `max(40dvh,20rem)`).

use gpui::{
    Context, Div, FontWeight, InteractiveElement, ParentElement, SharedString, Stateful, Styled,
    StyledText, Window, div, px, svg,
};

use crate::i18n::{Language, LocaleSet, RichStyle, Values};
use crate::projects::icons::{Icon, svg_bytes};
use crate::projects_view::ProjectsView;
use crate::settings_surface::render::{
    backup_format_select, language_select, selector_row, theme_select, warning_row,
};
use crate::settings_surface::{
    CheckboxField, PickKind, SettingsSurface, backup_path_warning_keys, project_path_warning_keys,
};
use crate::setup::{SetupPage, SetupScreen};
use crate::theme::Theme;
use crate::view_actions::{on_setup_click, on_view_open_change};
use crate::widgets::button::{Button, ButtonIcon};
use crate::widgets::form::Checkbox;
use crate::widgets::input::Input;

/// The wizard's heading key per page — the old pages pass
/// `tc("setup:{page-kebab}:heading")`.
fn heading_key(page: SetupPage) -> &'static str {
    match page {
        SetupPage::Appearance => "setup:appearance:heading",
        SetupPage::UnityHub => "setup:unity-hub:heading",
        SetupPage::Unity => "setup:unity:heading",
        SetupPage::ProjectPath => "setup:project-path:heading",
        SetupPage::Backups => "setup:backups:heading",
        SetupPage::SystemSetting => "setup:system-setting:heading",
    }
}

/// The theme's rich-text style: base `--foreground`, `<code>` chips on
/// `--secondary` — the settings screen's [`RichStyle`] usage.
fn rich_style(theme: &Theme) -> RichStyle {
    RichStyle {
        base_color: theme.colors.foreground.into(),
        chip_background: theme.colors.secondary.into(),
        chip_foreground: theme.colors.secondary_foreground.into(),
        ..Default::default()
    }
}

/// The muted variant for `CardDescription` paragraphs: the old UI's
/// description `<p>` carries `text-muted-foreground`, and a run's color
/// overrides the element's, so the base run must carry it too.
fn rich_style_muted(theme: &Theme) -> RichStyle {
    RichStyle {
        base_color: theme.colors.muted_foreground.into(),
        ..rich_style(theme)
    }
}

/// The card-context variant: the old setup `Card` sets
/// `text-card-foreground`, so plain runs inherit that rather than the page
/// foreground; the rich base run must carry it too.
fn rich_style_card(theme: &Theme) -> RichStyle {
    RichStyle {
        base_color: theme.colors.card_foreground.into(),
        ..rich_style(theme)
    }
}

/// A base paragraph over a plain locale string (`whitespace-normal`).
fn desc_base(theme: &Theme, text: impl Into<SharedString>) -> Div {
    let text: SharedString = text.into();
    div()
        .text_size(theme.typography.base)
        .whitespace_normal()
        .child(text.to_string())
}

/// A base-sm paragraph over a plain locale string
/// (`whitespace-normal text-sm`).
fn desc_sm(theme: &Theme, text: impl Into<SharedString>) -> Div {
    let text: SharedString = text.into();
    div()
        .text_size(theme.typography.sm)
        .whitespace_normal()
        .child(text.to_string())
}

/// A base-sm muted paragraph (`whitespace-normal text-sm
/// text-muted-foreground`).
fn desc_sm_muted(theme: &Theme, text: impl Into<SharedString>) -> Div {
    let text: SharedString = text.into();
    div()
        .text_size(theme.typography.sm)
        .whitespace_normal()
        .text_color(theme.colors.muted_foreground)
        .child(text.to_string())
}

/// A base-sm description paragraph over a markup-bearing locale string
/// (the old `tc()` over keys with `<br>`): styled runs, same paragraph
/// metrics as [`desc_sm`].
fn desc_sm_rich(theme: &Theme, locales: &LocaleSet, language: Language, key: &'static str) -> Div {
    let (text, runs) = rich_style_muted(theme).styled_parts(&locales.translate_rich(
        language,
        key,
        &Values::new(),
    ));
    div()
        .text_size(theme.typography.sm)
        .whitespace_normal()
        .text_color(theme.colors.muted_foreground)
        .child(StyledText::new(text).with_runs(runs))
}

/// The warnings container: `div.flex.flex-col.gap-1` over the warning
/// keys.
fn warning_list(
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    keys: &[&'static str],
) -> Div {
    let spacing = &theme.spacing;
    let rows: Vec<Div> = keys
        .iter()
        .map(|key| warning_row(theme, locales, language, key, false))
        .collect();
    div().flex().flex_col().gap(spacing.sp_1).children(rows)
}

/// The old `Input` in a disabled state (the `FilePathRow`'s value face).
fn disabled_input(theme: &Theme, name: &str, value: &str) -> Stateful<Div> {
    let name: SharedString = format!("alcom-setup-{name}").into();
    Input::new(name, value).disabled(true).build(theme)
}

/// The old `FilePathRow`: the disabled value input beside the Select
/// button (`flex gap-2 items-center`). The wizard's rows never carry the
/// Open Location button (`withOpen={false}` everywhere).
#[allow(clippy::too_many_arguments)]
fn file_path_row(
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    name: &str,
    path: &str,
    not_found_message: Option<&str>,
    pick: PickKind,
    cx: &mut Context<ProjectsView>,
) -> Div {
    let spacing = &theme.spacing;
    let colors = &theme.colors;
    let select_label = locales
        .t(language, "general:button:select", &Values::new())
        .into_owned();
    let weak = cx.entity().downgrade();
    let pick_id: &'static str = match pick {
        PickKind::UnityHub => "alcom-setup-pick-unity-hub",
        PickKind::ProjectDefaultPath => "alcom-setup-pick-project-default-path",
        PickKind::ProjectBackupPath => "alcom-setup-pick-project-backup-path",
        PickKind::Unity => "alcom-setup-pick-unity",
    };

    let mut row = div().flex().gap(spacing.sp_2).items_center();
    if path.is_empty() && not_found_message.is_some() {
        row = row.child(
            disabled_input(theme, name, not_found_message.unwrap_or_default())
                .flex_1()
                .text_color(colors.destructive),
        );
    } else {
        row = row.child(disabled_input(theme, name, path).flex_1());
    }
    row = row.child(
        Button::new(pick_id, select_label)
            .on_click(on_setup_click(&weak, move |screen, cx| {
                screen.settings.pick(pick);
                cx.notify();
            }))
            .build(theme),
    );
    row
}

/// The checkbox switch: the old `div > label.flex.items-center.gap-2`
/// beside the `text-sm whitespace-normal` description paragraph.
#[allow(clippy::too_many_arguments)]
fn switch_row(
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    field: CheckboxField,
    label_key: &'static str,
    desc_key: &'static str,
    checked: bool,
    desc_muted: bool,
    screen: &mut SetupScreen,
    cx: &mut Context<ProjectsView>,
) -> Div {
    let spacing = &theme.spacing;
    let weak = cx.entity().downgrade();
    let name: SharedString = format!("alcom-setup-checkbox-{field:?}").into();
    let handle = screen.settings.checkbox_focus_handle(field, cx);
    let checkbox = Checkbox::new(name, checked)
        .focus_handle(&handle)
        .on_change(on_view_open_change(&weak, move |checked, view, cx| {
            if let Some(screen) = view.setup.as_mut() {
                screen.settings.set_checkbox(field, checked);
            }
            cx.notify();
        }))
        .build(theme);
    // The old UI renders these through react-i18next's `Trans`, so locale
    // markup (`<code>`, `<br/>`) becomes styled runs instead of raw text;
    // the rich path keeps that invariant here (the system-setting page's
    // label carries `<code>` tags).
    let (label_text, label_runs) = rich_style_card(theme).styled_parts(&locales.translate_rich(
        language,
        label_key,
        &Values::new(),
    ));
    let label_row = div()
        .flex()
        .items_center()
        .gap(spacing.sp_2)
        .child(checkbox)
        .child(div().child(StyledText::new(label_text).with_runs(label_runs)));
    let desc_rich = locales.translate_rich(language, desc_key, &Values::new());
    let desc = if desc_muted {
        let (text, runs) = rich_style_muted(theme).styled_parts(&desc_rich);
        div()
            .text_size(theme.typography.sm)
            .whitespace_normal()
            .text_color(theme.colors.muted_foreground)
            .child(StyledText::new(text).with_runs(runs))
    } else {
        let (text, runs) = rich_style_card(theme).styled_parts(&desc_rich);
        div()
            .text_size(theme.typography.sm)
            .whitespace_normal()
            .child(StyledText::new(text).with_runs(runs))
    };
    div().child(label_row).child(desc)
}

/// The StepCard: `Card.w-48.p-4` over the `ol.flex.flex-col.gap-2` of
/// step links. The old li color checks `finished` first; the icon checks
/// `active` first.
fn step_card(
    theme: &Theme,
    screen: &SetupScreen,
    locales: &LocaleSet,
    language: Language,
    cx: &mut Context<ProjectsView>,
) -> Div {
    let spacing = &theme.spacing;
    let colors = &theme.colors;
    let radii = &theme.radii;
    let nav = screen.nav();
    let weak = cx.entity().downgrade();

    let steps: Vec<Div> = nav
        .pages
        .iter()
        .map(|page| {
            let finished = page.is_finished(nav.flags);
            let active = nav.page == Some(*page);
            let page = *page;
            let text_color = if finished {
                colors.success
            } else if active {
                colors.foreground
            } else {
                colors.foreground.opacity(0.5)
            };
            let icon = if active {
                Icon::CircleChevronRight
            } else if finished {
                Icon::CircleCheck
            } else {
                Icon::Circle
            };
            let clickable = active || finished;
            let label: SharedString = locales
                .t(
                    language,
                    &format!("setup:steps card:{}", page.id()),
                    &Values::new(),
                )
                .into_owned()
                .into();

            let mut link = div()
                .flex()
                .gap(spacing.sp_1)
                .child(
                    div().flex_shrink_0().w(px(24.0)).h(px(24.0)).child(
                        svg()
                            .data(&svg_bytes(icon, text_color))
                            .text_color(text_color)
                            .w_full()
                            .h_full(),
                    ),
                )
                .child(
                    div()
                        .text_size(theme.typography.base)
                        .child(StyledText::new(label)),
                );
            if clickable {
                link = link.cursor_pointer();
                link.interactivity()
                    .on_click(on_setup_click(&weak, move |screen, cx| {
                        screen.goto(page);
                        cx.notify();
                    }));
            }

            div()
                .flex()
                .gap(spacing.sp_1)
                .text_color(text_color)
                .child(link)
        })
        .collect();

    div()
        .w(px(192.0))
        .flex_shrink_0()
        .rounded(radii.lg)
        .border(spacing.h_px)
        .border_color(colors.border)
        .bg(colors.card)
        .text_color(colors.card_foreground)
        .shadow(vec![crate::widgets::tinted_shadow(
            &theme.shadows.xs,
            colors.derived_shadow_xs,
            1.0,
        )])
        .p(spacing.sp_4)
        .child(div().flex().flex_col().gap(spacing.sp_2).children(steps))
}

/// The wizard body (ticket #018): the whole centered surface — StepCard
/// beside the page card.
pub fn body(
    window: &mut Window,
    screen: &mut SetupScreen,
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    cx: &mut Context<ProjectsView>,
) -> Div {
    let spacing = &theme.spacing;
    let colors = &theme.colors;
    let radii = &theme.radii;

    let is_initial = screen.nav().is_initial();
    let current_page = screen.page();
    let prev_page = screen.nav().prev_page();
    let compact = screen
        .settings
        .load
        .data()
        .map(|data| data.gui_compact)
        .unwrap_or(false);

    // The old card: `w-120`/`w-96` over `min-w-[50vw]` and
    // `min-h-[max(50dvh,20rem)]` (`compact:` `max(40dvh,20rem)`).
    let viewport = window.viewport_size();
    let min_width = px(viewport.width.as_f32() * 0.5);
    let min_height = px((viewport.height.as_f32() * if compact { 0.4 } else { 0.5 }).max(320.0));

    // The old heading: the initial view (no finished pages) welcomes over
    // the page heading, which only shows once the wizard has progress.
    let heading: SharedString = if is_initial {
        locales
            .t(language, "setup:entry:welcome", &Values::new())
            .into_owned()
            .into()
    } else {
        match current_page {
            Some(page) => locales
                .t(language, heading_key(page), &Values::new())
                .into_owned()
                .into(),
            None => locales
                .t(language, "setup:finish:heading", &Values::new())
                .into_owned()
                .into(),
        }
    };

    // The header: `CardHeader` over `h1.text-center` — the heading size
    // (text-2xl) at the inherited normal weight.
    let header = div()
        .w_full()
        .text_center()
        .text_size(theme.typography.x2l)
        .child(StyledText::new(heading));

    // The `pb-4` spacer.
    let spacer_4 = div().h(spacing.sp_4);

    // The initial view's welcome description + `pb-3` spacer.
    let initial_block: Vec<Div> = if is_initial {
        // The old `tc()` over a markup-bearing key: ja and ko put a `<br>`
        // in this string, and the plain path would print it literally.
        let (welcome, welcome_runs) = rich_style_muted(theme).styled_parts(
            &locales.translate_rich(language, "setup:entry:welcome description", &Values::new()),
        );
        vec![
            div()
                .w_full()
                .text_center()
                .text_size(theme.typography.lg)
                .text_color(colors.muted_foreground)
                .whitespace_normal()
                .child(StyledText::new(welcome).with_runs(welcome_runs)),
            div().h(spacing.sp_3),
        ]
    } else {
        Vec::new()
    };

    // The body: the settings query's result gates it (`!data` renders the
    // loading paragraph).
    let body: Div = if screen.settings.load.data().is_none() {
        div().child(
            locales
                .t(language, "setup:loading", &Values::new())
                .into_owned(),
        )
    } else {
        page_body(screen, theme, locales, language, cx)
    };

    // The `grow` spacer.
    let grow = div().flex_1();

    // The footer: `CardFooter`'s `p-0 pt-3 items-end flex-row gap-2
    // justify-end` over Back (when there is a previous page) and Next.
    let back_label = locales
        .t(language, "setup:back", &Values::new())
        .into_owned();
    let next_label = if current_page.is_none() {
        locales
            .t(language, "setup:finish:next", &Values::new())
            .into_owned()
    } else {
        locales
            .t(language, "setup:next", &Values::new())
            .into_owned()
    };
    let weak_back = cx.entity().downgrade();
    let weak_next = cx.entity().downgrade();
    // The old footer: `CardFooter` `p-0 pt-3 items-end flex-row gap-2
    // justify-end compact:-m-2` (-setup-page-base.tsx:111) — the compact
    // negative margin pulls the row into the card's padding.
    let mut footer = div()
        .flex()
        .flex_row()
        .items_end()
        .gap(spacing.sp_2)
        .justify_end()
        .pt(spacing.sp_3);
    if compact {
        footer = footer.m(px(-spacing.sp_2.as_f32()));
    }
    if prev_page.is_some() {
        footer = footer.child(
            Button::new("alcom-setup-back", back_label)
                .on_click(on_setup_click(&weak_back, |screen, cx| {
                    screen.back();
                    cx.notify();
                }))
                .build(theme),
        );
    }
    footer = footer.child(
        Button::new("alcom-setup-next", next_label)
            .on_click(on_setup_click(&weak_next, |screen, cx| {
                screen.next();
                cx.notify();
            }))
            .build(theme),
    );

    let column = div()
        .flex()
        .flex_col()
        .w_full()
        // The old column: `gap-3 compact:gap-2` (-setup-page-base.tsx:88).
        .gap(if compact { spacing.sp_2 } else { spacing.sp_3 })
        .child(header)
        .child(spacer_4)
        .children(initial_block)
        .child(body)
        .child(grow)
        .child(footer);

    let card = div()
        .w(if is_initial { px(480.0) } else { px(384.0) })
        .min_w(min_width)
        .min_h(min_height)
        .rounded(radii.lg)
        .border(spacing.h_px)
        .border_color(colors.border)
        .bg(colors.card)
        .text_color(colors.card_foreground)
        .shadow(vec![crate::widgets::tinted_shadow(
            &theme.shadows.xs,
            colors.derived_shadow_xs,
            1.0,
        )])
        .p(spacing.sp_4)
        .flex()
        .gap(spacing.sp_3)
        .child(column);

    let mut inner = div().flex().gap(spacing.sp_4);
    if !is_initial {
        inner = inner.child(step_card(theme, screen, locales, language, cx));
    }
    inner = inner.child(card);

    div()
        .w_full()
        .flex()
        .items_center()
        .justify_center()
        .child(inner)
}

/// The page body: the old per-page `Body` components.
fn page_body(
    screen: &mut SetupScreen,
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    cx: &mut Context<ProjectsView>,
) -> Div {
    match screen.page() {
        Some(SetupPage::Appearance) => appearance_body(theme, locales, language, screen, cx),
        Some(SetupPage::UnityHub) => unity_hub_body(theme, locales, language, screen, cx),
        Some(SetupPage::Unity) => unity_body(theme, locales, language, screen, cx),
        Some(SetupPage::ProjectPath) => project_path_body(theme, locales, language, screen, cx),
        Some(SetupPage::Backups) => backups_body(theme, locales, language, screen, cx),
        Some(SetupPage::SystemSetting) => system_setting_body(theme, locales, language, screen, cx),
        None => finish_body(theme, locales, language),
    }
}

/// The appearance page: the description plus the two selectors and the two
/// switches.
fn appearance_body(
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    screen: &mut SetupScreen,
    cx: &mut Context<ProjectsView>,
) -> Div {
    let spacing = &theme.spacing;
    let animation = screen
        .settings
        .load
        .data()
        .map(|data| data.gui_animation)
        .unwrap_or(false);
    let compact = screen
        .settings
        .load
        .data()
        .map(|data| data.gui_compact)
        .unwrap_or(false);
    div()
        .flex()
        .flex_col()
        .gap(spacing.sp_3)
        .child(desc_sm_rich(
            theme,
            locales,
            language,
            "setup:appearance:description",
        ))
        .child(selector_row(
            theme,
            locales,
            language,
            "settings:language",
            language_select(
                &mut screen.settings,
                theme,
                locales,
                "alcom-setup-language",
                cx,
            ),
        ))
        .child(selector_row(
            theme,
            locales,
            language,
            "settings:theme",
            theme_select(
                &mut screen.settings,
                theme,
                locales,
                language,
                "alcom-setup-theme",
                cx,
            ),
        ))
        .child(switch_row(
            theme,
            locales,
            language,
            CheckboxField::GuiAnimation,
            "settings:gui animation",
            "settings:gui animation description",
            animation,
            false,
            screen,
            cx,
        ))
        .child(switch_row(
            theme,
            locales,
            language,
            CheckboxField::GuiCompact,
            "settings:gui compact",
            "settings:gui compact description",
            compact,
            false,
            screen,
            cx,
        ))
}

/// The unity-hub page: the installed hub's path row, or the download /
/// recheck buttons, the detection-failed accordion, and the not-found
/// line.
#[allow(clippy::too_many_arguments)]
fn unity_hub_body(
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    screen: &mut SetupScreen,
    cx: &mut Context<ProjectsView>,
) -> Div {
    let spacing = &theme.spacing;
    let colors = &theme.colors;
    let radii = &theme.radii;
    let hub_path = screen
        .settings
        .load
        .data()
        .map(|data| data.unity_hub.clone())
        .unwrap_or_default();
    let hub_installed = !hub_path.is_empty();

    let desc = desc_sm_rich(theme, locales, language, "setup:unity-hub:description");
    if hub_installed {
        let using: SharedString = format!(
            "{}:",
            locales
                .t(
                    language,
                    "setup:unity-hub:using this unity hub",
                    &Values::new()
                )
                .into_owned()
        )
        .into();
        return div()
            .flex()
            .flex_col()
            .gap(spacing.sp_3)
            .child(desc)
            .child(div().h(spacing.sp_4))
            .child(desc_sm_muted(theme, using))
            .child(file_path_row(
                theme,
                locales,
                language,
                "unity-hub",
                &hub_path,
                Some("Unity Hub Not Found"),
                PickKind::UnityHub,
                cx,
            ));
    }

    let weak_download = cx.entity().downgrade();
    let download_url = locales
        .t(language, "setup:unity-hub:unity hub link", &Values::new())
        .into_owned();
    let download = Button::new(
        "alcom-setup-download-unity-hub",
        locales
            .t(
                language,
                "setup:unity-hub:download unity hub from unity.com",
                &Values::new(),
            )
            .into_owned(),
    )
    .on_click(on_setup_click(&weak_download, move |screen, _cx| {
        // The old un-awaited command: a rejection is
        // console-only.
        if let Err(err) = screen.open_url(download_url.clone(), true) {
            log::error!("the Unity Hub link failed to open: {err:?}");
        }
    }))
    .build(theme);
    let weak_recheck = cx.entity().downgrade();
    let recheck = Button::new(
        "alcom-setup-recheck-unity-hub",
        locales
            .t(
                language,
                "setup:unity-hub:recheck installation",
                &Values::new(),
            )
            .into_owned(),
    )
    .on_click(on_setup_click(&weak_recheck, |screen, cx| {
        screen.recheck_hub();
        cx.notify();
    }))
    .build(theme);

    // The accordion: collapsed by default (the old `Accordion
    // type="single" collapsible` without `defaultOpen`).
    let weak_trigger = cx.entity().downgrade();
    let hub_open = screen.hub_collapsed_open;
    let mut trigger = div()
        .flex()
        .flex_1()
        .items_start()
        .justify_between()
        .gap(spacing.sp_4)
        .rounded(radii.md)
        .py(spacing.sp_4)
        .text_left()
        .font_weight(FontWeight::MEDIUM)
        .text_size(theme.typography.sm)
        .cursor_pointer()
        .child(
            div().child(
                locales
                    .t(
                        language,
                        "setup:unity-hub:detection failed collapse",
                        &Values::new(),
                    )
                    .into_owned(),
            ),
        );
    trigger = trigger.child(
        div().flex_shrink_0().w(px(16.0)).h(px(16.0)).child(
            svg()
                .data(&svg_bytes(
                    if hub_open {
                        Icon::ChevronUp
                    } else {
                        Icon::ChevronDown
                    },
                    colors.muted_foreground,
                ))
                .text_color(colors.muted_foreground)
                .w_full()
                .h_full(),
        ),
    );
    trigger
        .interactivity()
        .on_click(on_setup_click(&weak_trigger, |screen, cx| {
            screen.toggle_hub_collapsed();
            cx.notify();
        }));
    let accordion_children: Vec<Div> = if hub_open {
        vec![
            trigger,
            div().text_size(theme.typography.sm).child(
                div()
                    .pt(px(0.0))
                    .pb(spacing.sp_4)
                    .child(desc_sm(
                        theme,
                        locales
                            .t(
                                language,
                                "setup:unity-hub:detection failed description",
                                &Values::new(),
                            )
                            .into_owned(),
                    ))
                    .child(file_path_row(
                        theme,
                        locales,
                        language,
                        "unity-hub-manual",
                        &hub_path,
                        Some("Unity Hub Not Found"),
                        PickKind::UnityHub,
                        cx,
                    )),
            ),
        ]
    } else {
        vec![trigger]
    };

    let not_found: SharedString = locales
        .t(language, "setup:unity-hub:not found", &Values::new())
        .into_owned()
        .into();

    div()
        .flex()
        .flex_col()
        .gap(spacing.sp_3)
        .child(desc)
        .child(div().h(px(16.0)))
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(spacing.sp_2)
                .child(download)
                .child(recheck),
        )
        .child(div().w_full().children(accordion_children))
        .child(
            div().flex().w_full().child(
                div()
                    .text_color(colors.destructive)
                    .child(StyledText::new(not_found)),
            ),
        )
}

/// The unity page: the recommended version's status, the install buttons,
/// and the not-found warning.
fn unity_body(
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    screen: &mut SetupScreen,
    cx: &mut Context<ProjectsView>,
) -> Div {
    let spacing = &theme.spacing;
    let colors = &theme.colors;
    let Some(versions) = screen.unity_versions.clone() else {
        return div().child(
            locales
                .t(language, "setup:loading", &Values::new())
                .into_owned(),
        );
    };
    let recommended = versions.recommended_6000_0_version.clone();
    let install_link = versions.install_recommended_6000_0_version_link.clone();
    let installed = super::recommended_6000_0_installed(&versions);
    let not_found = screen.not_found_unity;
    let rechecking = screen.rechecking_unity;

    let required = desc_base(
        theme,
        locales
            .t(language, "setup:unity:unity required", &Values::new())
            .into_owned(),
    );
    let recommends = desc_base(
        theme,
        locales
            .t(
                language,
                "sidebar:dialog:vrchat recommends unity",
                &Values::new().var("unity", recommended.clone()),
            )
            .into_owned(),
    );
    let other_versions = desc_sm_muted(
        theme,
        locales
            .t(language, "setup:unity:other versions", &Values::new())
            .into_owned(),
    );

    let status: Div = if installed {
        let installed_text: SharedString = locales
            .t(
                language,
                "setup:unity:installed",
                &Values::new().var("unity", recommended.clone()),
            )
            .into_owned()
            .into();
        div()
            .flex()
            .items_center()
            .gap(spacing.sp_2)
            .whitespace_normal()
            .text_color(colors.success)
            .child(
                div().flex_shrink_0().w(px(20.0)).h(px(20.0)).child(
                    svg()
                        .data(&svg_bytes(Icon::CircleCheck, colors.success))
                        .text_color(colors.success)
                        .w_full()
                        .h_full(),
                ),
            )
            .child(StyledText::new(installed_text))
    } else {
        let install_with_hub = desc_base(
            theme,
            locales
                .t(
                    language,
                    "sidebar:dialog:install with unity hub",
                    &Values::new(),
                )
                .into_owned(),
        );
        let warning: Option<Div> = not_found.then(|| {
            let (text, runs) = rich_style(theme).styled_parts(&locales.translate_rich(
                language,
                "projects:dialog:unity still not found",
                &Values::new().var("unity", recommended.clone()),
            ));
            warning_row_with_text(theme, text, runs)
        });
        let weak_open_hub = cx.entity().downgrade();
        let open_hub = Button::new(
            "alcom-setup-open-unity-hub",
            locales
                .t(language, "projects:dialog:open unity hub", &Values::new())
                .into_owned(),
        )
        .on_click(on_setup_click(&weak_open_hub, move |screen, _cx| {
            // The old `openUnityHub`: Nocheck open; a
            // rejection is a thrown-error toast.
            if let Err(err) = screen.open_url(install_link.clone(), false) {
                screen.throw(err);
            }
        }))
        .build(theme);
        let weak_recheck = cx.entity().downgrade();
        let recheck = Button::new(
            "alcom-setup-recheck-unity",
            locales
                .t(
                    language,
                    "general:button:check installation",
                    &Values::new(),
                )
                .into_owned(),
        )
        .disabled(rechecking)
        .icon(
            ButtonIcon::new(
                svg_bytes(Icon::LoaderCircle, colors.primary_foreground),
                px(16.0),
                colors.primary_foreground,
            )
            .spinning(rechecking),
        )
        .on_click(on_setup_click(&weak_recheck, |screen, cx| {
            screen.recheck_unity();
            cx.notify();
        }))
        .build(theme);
        let mut column = div().flex().flex_col().gap(spacing.sp_3);
        column = column.child(install_with_hub);
        if let Some(warning) = warning {
            column = column.child(warning);
        }
        column = column.child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(spacing.sp_2)
                .child(open_hub)
                .child(recheck),
        );
        column
    };

    div()
        .flex()
        .flex_col()
        .gap(spacing.sp_3)
        .child(required)
        .child(recommends)
        .child(status)
        .child(other_versions)
}

/// The `WarningMessage` over already-translated rich text.
fn warning_row_with_text(theme: &Theme, text: String, runs: Vec<gpui::TextRun>) -> Div {
    let spacing = &theme.spacing;
    let colors = &theme.colors;
    div()
        .flex()
        .items_center()
        .gap(spacing.sp_2)
        .child(
            div().flex_shrink_0().w(px(20.0)).h(px(20.0)).child(
                svg()
                    .data(&svg_bytes(Icon::CircleAlert, colors.warning))
                    .text_color(colors.warning)
                    .w_full()
                    .h_full(),
            ),
        )
        .child(
            div()
                .text_size(theme.typography.sm)
                .whitespace_normal()
                .child(StyledText::new(text).with_runs(runs)),
        )
}

/// The project-path page: the description, the path row, and the warnings.
fn project_path_body(
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    screen: &mut SetupScreen,
    cx: &mut Context<ProjectsView>,
) -> Div {
    let spacing = &theme.spacing;
    let path = screen
        .settings
        .load
        .data()
        .map(|data| data.default_project_path.clone())
        .unwrap_or_default();
    let global = screen.settings.global();
    let is_windows = global.os_type == "WindowsNT";
    let keys = project_path_warning_keys(&path, is_windows, &global.app_data);
    div()
        .flex()
        .flex_col()
        .gap(spacing.sp_3)
        .child(desc_sm_rich(
            theme,
            locales,
            language,
            "setup:project-path:description",
        ))
        .child(file_path_row(
            theme,
            locales,
            language,
            "project-default-path",
            &path,
            None,
            PickKind::ProjectDefaultPath,
            cx,
        ))
        .child(warning_list(theme, locales, language, &keys))
}

/// The backups page: the location section, the warnings, and the archive
/// format selector.
fn backups_body(
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    screen: &mut SetupScreen,
    cx: &mut Context<ProjectsView>,
) -> Div {
    let spacing = &theme.spacing;
    let (path, format) = screen
        .settings
        .load
        .data()
        .map(|data| (data.project_backup_path.clone(), data.backup_format.clone()))
        .unwrap_or_default();
    let global = screen.settings.global();
    let is_windows = global.os_type == "WindowsNT";
    let keys = backup_path_warning_keys(&path, is_windows, &global.app_data);

    let select = backup_format_select(
        &mut screen.settings,
        theme,
        locales,
        language,
        "alcom-setup-backup-format",
        cx,
        format.as_str(),
    );

    let location: SharedString = locales
        .t(language, "setup:backups:location", &Values::new())
        .into_owned()
        .into();
    let archive: SharedString = locales
        .t(language, "setup:backups:archive", &Values::new())
        .into_owned()
        .into();

    div()
        .flex()
        .flex_col()
        .gap(spacing.sp_3)
        .child(
            div()
                .text_size(theme.typography.lg)
                .child(StyledText::new(location)),
        )
        .child(desc_sm(
            theme,
            locales
                .t(
                    language,
                    "setup:backups:location description",
                    &Values::new(),
                )
                .into_owned(),
        ))
        .child(file_path_row(
            theme,
            locales,
            language,
            "project-backup-path",
            &path,
            None,
            PickKind::ProjectBackupPath,
            cx,
        ))
        .child(warning_list(theme, locales, language, &keys))
        .child(div().h(spacing.sp_3))
        .child(
            div()
                .text_size(theme.typography.lg)
                .child(StyledText::new(archive)),
        )
        .child(desc_sm_rich(
            theme,
            locales,
            language,
            "settings:backup:format description",
        ))
        .child(select)
}

/// The system-setting page: the VCC-scheme switch (or the macOS bug
/// message) and the hostname warning.
fn system_setting_body(
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    screen: &mut SetupScreen,
    cx: &mut Context<ProjectsView>,
) -> Div {
    let spacing = &theme.spacing;
    let colors = &theme.colors;
    let global = screen.settings.global();
    let is_mac = global.os_type == "Darwin";
    let registers_alcom = global.registers_alcom_scheme;
    let use_alcom = screen
        .settings
        .load
        .data()
        .map(|data| data.use_alcom_for_vcc_protocol)
        .unwrap_or(false);

    let switch_block: Div = if !is_mac {
        switch_row(
            theme,
            locales,
            language,
            CheckboxField::UseAlcomForVccProtocol,
            if registers_alcom {
                "settings:register vcc and alcom scheme handlers"
            } else {
                "settings:use alcom for vcc scheme"
            },
            if registers_alcom {
                "setup:system-setting:vcc and alcom scheme description"
            } else {
                "setup:system-setting:vcc scheme description"
            },
            use_alcom,
            true,
            screen,
            cx,
        )
    } else {
        div().child(desc_sm_muted(
            theme,
            locales
                .t(
                    language,
                    "setup:system-setting:macos bug message",
                    &Values::new(),
                )
                .into_owned(),
        ))
    };

    // The hostname warning: `mt-3` over the `text-sm whitespace-normal
    // text-warning` paragraph — RICH, in the warning color.
    let hostname_warning: Option<Div> = screen.bad_hostname.then(|| {
        let style = RichStyle {
            base_color: colors.warning.into(),
            chip_background: colors.secondary.into(),
            chip_foreground: colors.secondary_foreground.into(),
            ..Default::default()
        };
        let (text, runs) = style.styled_parts(&locales.translate_rich(
            language,
            "setup:system-setting:hostname-with-non-ascii",
            &Values::new(),
        ));
        div().mt(spacing.sp_3).child(
            div()
                .text_size(theme.typography.sm)
                .whitespace_normal()
                .child(StyledText::new(text).with_runs(runs)),
        )
    });

    let mut column = div()
        .flex()
        .flex_col()
        .gap(spacing.sp_3)
        .child(switch_block);
    if let Some(warning) = hostname_warning {
        column = column.child(warning);
    }
    column
}

/// The finish view's body: the centered, full-size description.
fn finish_body(theme: &Theme, locales: &LocaleSet, language: Language) -> Div {
    let colors = &theme.colors;
    let (text, runs) = rich_style(theme).styled_parts(&locales.translate_rich(
        language,
        "setup:finish:description",
        &Values::new(),
    ));
    div()
        .w_full()
        .h_full()
        .flex()
        .justify_center()
        .items_center()
        .child(
            div()
                .text_size(theme.typography.lg)
                .text_color(colors.foreground)
                .whitespace_normal()
                .text_center()
                .child(StyledText::new(text).with_runs(runs)),
        )
}
