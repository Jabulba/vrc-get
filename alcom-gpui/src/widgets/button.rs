/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! The button widget — mirrors `vrc-get-gui/components/ui/button.tsx`
//! (shadcn button over the zinc palette).
//!
//! Keyboard parity: the old UI's `<button>` activates with Enter/Space and
//! shows a `focus-visible` ring; gpui fires `on_click` for focused elements
//! on Enter/Space keyup natively, and the ring maps to `.focus_visible()`.
//! The old UI's `uppercase` text transform has no gpui text-style
//! equivalent, so solid variants uppercase the label in Rust (same visual
//! result).

use gpui::prelude::*;
use gpui::{
    App, ClickEvent, Div, ElementId, FocusHandle, FontWeight, IntoElement, Pixels, Rgba,
    SharedString, Stateful, Styled, StyledText, TimedTransformation, Transformation, Window, div,
    px, svg,
};
use std::time::Duration;

use crate::theme::Theme;
use crate::widgets::{ClickAction, focus_ring, tinted_shadow};

/// The button variants from `buttonVariants` in `components/ui/button.tsx`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ButtonVariant {
    /// `default` — solid primary.
    #[default]
    Default,
    /// `destructive` — solid destructive.
    Destructive,
    /// `warning` — solid warning.
    Warning,
    /// `secondary` — solid secondary.
    Secondary,
    /// `ghost` — transparent, accent hover.
    Ghost,
    /// `ghost-destructive` — transparent, destructive text and hover tint.
    GhostDestructive,
    /// `info` — solid info.
    Info,
    /// `success` — solid success.
    Success,
}

/// The button sizes from `buttonVariants` in `components/ui/button.tsx`.
///
/// Under the old UI's root `data-compact` attribute each size shrinks one
/// step (button.tsx's `compact:` classes); [`Theme::compact`] drives the
/// same shrink in [`Button::build`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ButtonSize {
    /// `default` — `h-9 px-4 py-2`, `gap-2`, `text-sm`.
    #[default]
    Default,
    /// `sm` — `h-8 px-3 gap-1.5`.
    Sm,
    /// `icon` — `size-9` square.
    Icon,
    /// `icon-xs` — `size-6` square.
    IconXs,
}

/// A leading icon for [`Button`]: svg bytes (the host builds them — see
/// `crate::projects::icons` for the lucide set), a square size, and the
/// stroke/tint color. gpui paints the svg as an alpha mask tinted by
/// `text_color`; pass the same color to both.
#[derive(Clone)]
pub struct ButtonIcon {
    bytes: Vec<u8>,
    size: Pixels,
    color: gpui::Rgba,
    spin: bool,
}

impl ButtonIcon {
    pub fn new(bytes: Vec<u8>, size: Pixels, color: gpui::Rgba) -> Self {
        Self {
            bytes,
            size,
            color,
            spin: false,
        }
    }

    /// The old `animate-spin`: one full turn per second around the icon's
    /// center (the refresh and opening-Unity feedback).
    pub fn spinning(mut self, spinning: bool) -> Self {
        self.spin = spinning;
        self
    }
}

/// The ghost button's hover background — `hover:bg-accent` in light mode,
/// `dark:hover:bg-accent/50` in dark. Shared by the kit's Ghost variant and
/// the hand-built ghost controls (sidebar entries, view-mode toggle).
pub fn ghost_hover_bg(theme: &Theme) -> Rgba {
    if theme.is_dark {
        theme
            .colors
            .accent
            .opacity(theme.effects.hover_ghost_dark_alpha)
    } else {
        theme.colors.accent
    }
}

/// A hand-built button.
///
/// Hosts own the [`FocusHandle`] (pass it with [`Button::focus_handle`]) so
/// focus survives across frames; without one the button stays mouse-only.
/// Disabled buttons drop the focus handle too — HTML disabled buttons leave
/// the tab order, and gpui has no `pointer-events-none`, so the click
/// listener is dropped as well.
///
/// Icon support mirrors the old UI's navbar buttons: [`Button::icon_only`]
/// builds the label-less icon buttons (refresh, dropdown chevron),
/// [`Button::icon`] adds a leading icon to a labeled button (view toggle),
/// and [`Button::px`] / [`Button::rounded_left_none`] /
/// [`Button::rounded_right_none`] carry the split-button class overrides
/// (`pl-2 pr-2`, `rounded-l-none`, `rounded-r-none`).
pub struct Button {
    id: ElementId,
    label: Option<SharedString>,
    icon: Option<ButtonIcon>,
    variant: ButtonVariant,
    size: ButtonSize,
    disabled: bool,
    focus_handle: Option<FocusHandle>,
    on_click: Option<Box<ClickAction>>,
    padding_x: Option<(Pixels, Pixels)>,
    square_left_corner: bool,
    square_right_corner: bool,
    /// The old UI's `HNavBarButton` wrapper (components/layout.tsx:84-95):
    /// opts out of the compact height shrink.
    navbar: bool,
}

impl Button {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: Some(label.into()),
            icon: None,
            variant: ButtonVariant::default(),
            size: ButtonSize::default(),
            disabled: false,
            focus_handle: None,
            on_click: None,
            padding_x: None,
            square_left_corner: false,
            square_right_corner: false,
            navbar: false,
        }
    }

    /// An icon-only button — no label child, so the icon centers without a
    /// stray gap. Pair with [`Button::icon`].
    pub fn icon_only(id: impl Into<ElementId>) -> Self {
        Self {
            label: None,
            ..Self::new(id, SharedString::default())
        }
    }

    /// A leading icon before the label (the old UI's view toggle:
    /// `LayoutList` + `ml-2` text — the size's `gap-2` provides the gap).
    pub fn icon(mut self, icon: ButtonIcon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Overrides the horizontal padding — the old UI's `pl-*`/`pr-*` class
    /// overrides on the split buttons (`pl-4 pr-3`, `pl-2 pr-2`).
    pub fn px(mut self, left: Pixels, right: Pixels) -> Self {
        self.padding_x = Some((left, right));
        self
    }

    /// Squares the left corners (`rounded-l-none`).
    pub fn rounded_left_none(mut self) -> Self {
        self.square_left_corner = true;
        self
    }

    /// Squares the right corners (`rounded-r-none`).
    pub fn rounded_right_none(mut self) -> Self {
        self.square_right_corner = true;
        self
    }

    /// Marks this as the old UI's `HNavBarButton` (components/layout.tsx:
    /// 84-95): navbar buttons opt out of the compact shrink (`compact:h-9`
    /// for text sizes, `compact:size-9` for icon sizes), keeping the
    /// navbar height constant. Only meaningful under [`Theme::compact`];
    /// pairs with the `Default`/`Icon*` sizes the old wrapper supports.
    pub fn navbar(mut self) -> Self {
        self.navbar = true;
        self
    }

    pub fn variant(mut self, variant: ButtonVariant) -> Self {
        self.variant = variant;
        self
    }

    pub fn size(mut self, size: ButtonSize) -> Self {
        self.size = size;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Tracks the given focus handle: the button becomes a tab stop, shows
    /// the focus ring when keyboard-focused, and activates on Enter/Space.
    pub fn focus_handle(mut self, focus_handle: &FocusHandle) -> Self {
        self.focus_handle = Some(focus_handle.clone());
        self
    }

    pub fn on_click(
        mut self,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(on_click));
        self
    }

    /// Renders the button from theme tokens only.
    pub fn build(self, theme: &Theme) -> Stateful<Div> {
        let colors = &theme.colors;
        let spacing = &theme.spacing;
        let effects = &theme.effects;

        // `uppercase` on the solid variants (button.tsx).
        let label = self.label.map(|label| {
            if matches!(
                self.variant,
                ButtonVariant::Default
                    | ButtonVariant::Destructive
                    | ButtonVariant::Warning
                    | ButtonVariant::Secondary
                    | ButtonVariant::Info
                    | ButtonVariant::Success
            ) {
                SharedString::from(label.to_string().to_uppercase())
            } else {
                label
            }
        });

        let mut element = div()
            .id(self.id)
            .flex()
            .flex_shrink_0()
            .items_center()
            .justify_center()
            .rounded(theme.radii.md)
            .whitespace_nowrap()
            .font_weight(FontWeight::MEDIUM)
            .text_size(theme.typography.sm)
            .cursor_pointer();

        // Size geometry (button.tsx size variants; `size(<len>)` sets both
        // dimensions from one token). Under the old UI's root
        // `data-compact` attribute each size shrinks one step (button.tsx
        // `compact:` classes): default h-8, sm h-7, icon size-8, icon-xs
        // size-5.
        element = match self.size {
            ButtonSize::Default => element
                .h(if theme.compact {
                    spacing.h_8
                } else {
                    spacing.h_9
                })
                .px(spacing.sp_4)
                .py(spacing.sp_2)
                .gap(spacing.sp_2),
            ButtonSize::Sm => element
                .h(if theme.compact {
                    spacing.h_7
                } else {
                    spacing.h_8
                })
                .px(spacing.sp_3)
                .gap(spacing.sp_1_5),
            ButtonSize::Icon => element.size(if theme.compact {
                spacing.h_8
            } else {
                spacing.h_9
            }),
            ButtonSize::IconXs => element.size(if theme.compact {
                spacing.h_5
            } else {
                spacing.h_6
            }),
        };

        // `HNavBarButton` (components/layout.tsx:84-95): navbar buttons opt
        // out of the compact shrink — `compact:h-9` (text sizes) /
        // `compact:size-9` (icon sizes) — keeping the navbar height
        // constant. The old wrapper only supports the default/icon sizes.
        if self.navbar && theme.compact {
            element = match self.size {
                ButtonSize::Icon | ButtonSize::IconXs => element.size(spacing.h_9),
                _ => element.h(spacing.h_9),
            };
        }

        // `pl-*`/`pr-*` class overrides on the split buttons.
        if let Some((left, right)) = self.padding_x {
            element = element.pl(left).pr(right);
        }

        // `rounded-l-none` / `rounded-r-none` on the split buttons: zero
        // out the corresponding corners of the `rounded-md` base.
        if self.square_left_corner {
            element = element.rounded_l(px(0.0));
        }
        if self.square_right_corner {
            element = element.rounded_r(px(0.0));
        }

        // Variant colors: resting background, text, hover background, focus
        // ring color, and (solid variants) the shadow tint color.
        let (background, foreground, hover_background, ring, shadow_tint) = match self.variant {
            ButtonVariant::Default => (
                Some(colors.primary),
                colors.primary_foreground,
                Some(colors.primary.opacity(effects.hover_solid_alpha)),
                colors.derived_focus_ring,
                Some(colors.primary),
            ),
            ButtonVariant::Destructive => (
                Some(colors.destructive),
                colors.destructive_foreground,
                Some(colors.destructive.opacity(effects.hover_solid_alpha)),
                colors.derived_focus_ring_destructive,
                Some(colors.destructive),
            ),
            ButtonVariant::Warning => (
                Some(colors.warning),
                colors.warning_foreground,
                Some(colors.warning.opacity(effects.hover_solid_alpha)),
                colors.derived_focus_ring,
                Some(colors.warning),
            ),
            ButtonVariant::Secondary => (
                Some(colors.secondary),
                colors.secondary_foreground,
                Some(colors.secondary.opacity(effects.hover_secondary_alpha)),
                colors.derived_focus_ring,
                Some(colors.secondary),
            ),
            ButtonVariant::Ghost => (
                None,
                colors.accent_foreground,
                // `hover:bg-accent` light, `dark:hover:bg-accent/50` dark.
                Some(ghost_hover_bg(theme)),
                colors.derived_focus_ring,
                None,
            ),
            ButtonVariant::GhostDestructive => (
                None,
                colors.destructive,
                Some(
                    colors
                        .destructive
                        .opacity(effects.hover_destructive_ghost_alpha),
                ),
                colors.derived_focus_ring,
                None,
            ),
            ButtonVariant::Info => (
                Some(colors.info),
                colors.info_foreground,
                Some(colors.info.opacity(effects.hover_solid_alpha)),
                colors.derived_focus_ring,
                Some(colors.info),
            ),
            ButtonVariant::Success => (
                Some(colors.success),
                colors.success_foreground,
                Some(colors.success.opacity(effects.hover_solid_alpha)),
                colors.derived_focus_ring,
                Some(colors.success),
            ),
        };

        if let Some(background) = background {
            element = element.bg(background);
        }
        element = element.text_color(foreground);

        // Solid-variant resting shadow: `shadow-sm` tinted with the
        // variant color at 50% (`shadow-<color>/50`).
        if let Some(shadow_tint) = shadow_tint {
            element = element.shadow(vec![tinted_shadow(
                &theme.shadows.sm,
                shadow_tint,
                effects.button_shadow_alpha,
            )]);
        }

        // Hover refinements, consolidated into a single `.hover()`: gpui
        // debug-asserts "hover style already set" when a second `.hover()`
        // lands on the same element. The old UI stacks `hover:bg-*` and
        // `hover:shadow-md` (solid) on one button.
        let hover_shadow = shadow_tint.map(|tint| {
            vec![tinted_shadow(
                &theme.shadows.md,
                tint,
                effects.button_shadow_alpha,
            )]
        });
        element = element.hover(move |style| {
            let mut style = style;
            if let Some(shadow) = &hover_shadow {
                style = style.shadow(shadow.clone());
            }
            if let Some(hover_background) = hover_background {
                style = style.bg(hover_background);
            }
            style
        });

        // `disabled:opacity-50 disabled:pointer-events-none` — the click
        // listener is dropped (and with it keyboard activation), so the
        // button is inert.
        if self.disabled {
            element = element.opacity(effects.disabled_opacity);
        } else {
            if let Some(on_click) = self.on_click {
                element = element.on_click(on_click);
            }
            if let Some(focus_handle) = &self.focus_handle {
                // `focus-visible:ring-[3px] ring-ring/50` (destructive: its
                // own ring color): gpui has no outline, so the ring is a
                // spread box shadow.
                element = element.track_focus(focus_handle).focus_visible(|style| {
                    style.shadow(vec![focus_ring(ring, spacing.ring_width)])
                });
            }
        }

        // The leading icon (navbar refresh / view toggle / chevron), then
        // the label when the button has one.
        if let Some(icon) = &self.icon {
            let mut icon_element = svg()
                .data(&icon.bytes)
                .text_color(icon.color)
                .w_full()
                .h_full();
            if icon.spin {
                icon_element =
                    icon_element.with_timed_transformation(TimedTransformation::rotation(
                        Duration::from_secs(1),
                        Transformation::default(),
                    ));
            }
            element = element.child(
                div()
                    .flex_shrink_0()
                    .w(icon.size)
                    .h(icon.size)
                    .child(icon_element),
            );
        }
        if let Some(label) = label {
            element = element.child(StyledText::new(label));
        }
        element
    }
}

/// The split-pair chrome — the old `flex divide-x` group (the GLOSSARY's
/// *split pair*): composes the two button halves into one rounded box.
/// The caller squares the inner corners on the halves' builders
/// ([`Button::rounded_right_none`] on the main action,
/// [`Button::rounded_left_none`] on the chevron); the helper lays the pair
/// out in a flex row and carries the divider on the chevron's slot
/// wrapper: Tailwind v4's `divide-x` puts a 1px inline-end border on
/// every child but the last, and `globals.css`' base layer
/// (`* { @apply border-border }`) colors it `--border` — the port
/// carries the equivalent line on the wrapper's leading edge, which
/// lands it at the same segment junction.
pub fn split_pair(theme: &Theme, main: impl IntoElement, chevron: impl IntoElement) -> Div {
    div().flex().flex_row().child(main).child(
        div()
            .border_l(theme.spacing.h_px)
            .border_color(theme.colors.border)
            .child(chevron),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Theme;
    use crate::widgets::test_support::{
        assert_pixel_near, capture_widget, count_pixels_near, parse_hex, pixel_rgb, point,
        redraw_window, simulate_key_press, to_hex,
    };
    use gpui::{
        AppContext, Context, IntoElement, Modifiers, Render, TestAppContext, VisualTestContext, px,
        size,
    };
    use std::cell::Cell;
    use std::rc::Rc;

    /// Host view: one button over the page background, click counter, owned
    /// focus handle.
    struct ButtonHost {
        theme: &'static Theme,
        variant: ButtonVariant,
        disabled: bool,
        /// The old UI's `HNavBarButton` wrapper: keeps the compact height.
        navbar: bool,
        focus_handle: FocusHandle,
        clicks: Rc<Cell<usize>>,
    }

    impl ButtonHost {
        fn new(
            theme: &'static Theme,
            variant: ButtonVariant,
            disabled: bool,
            cx: &mut Context<Self>,
        ) -> Self {
            Self {
                theme,
                variant,
                disabled,
                navbar: false,
                focus_handle: cx.focus_handle(),
                clicks: Rc::new(Cell::new(0)),
            }
        }
    }

    impl Render for ButtonHost {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            let clicks = Rc::clone(&self.clicks);
            let button = Button::new("host-button", "Ok")
                .variant(self.variant)
                .disabled(self.disabled)
                .focus_handle(&self.focus_handle)
                .on_click(move |_, _, _| clicks.set(clicks.get() + 1));
            let button = if self.navbar { button.navbar() } else { button };
            div()
                .size_full()
                .bg(self.theme.colors.background)
                .child(button.build(self.theme))
        }
    }

    fn clicks_of(window: &gpui::WindowHandle<ButtonHost>, cx: &TestAppContext) -> usize {
        cx.read_window(window, |entity, cx| entity.read(cx).clicks.get())
            .unwrap()
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn default_button_paints_primary_tokens_in_both_themes() {
        // (dark?, background token, foreground token) — light primary is
        // `#303036` on `#fafafa` text; dark primary is `#d5d5dd` on `#242429`.
        for (dark, background_hex, foreground_hex) in
            [(false, "#303036", "#fafafa"), (true, "#d5d5dd", "#242429")]
        {
            let theme = if dark { Theme::dark() } else { Theme::light() };
            let img = capture_widget(
                move |_, app| {
                    app.new(|cx| ButtonHost::new(theme, ButtonVariant::Default, false, cx))
                },
                size(px(120.0), px(60.0)),
            );

            // The button is h-9 (36px) at the window origin; its interior
            // away from the antialiased label must be the primary token.
            assert_pixel_near(
                &img,
                4,
                18,
                parse_hex(background_hex),
                2,
                &format!("primary background {background_hex}"),
            );
            // The uppercased label glyphs paint the primary-foreground token.
            assert!(
                count_pixels_near(&img, parse_hex(foreground_hex), 24) > 20,
                "expected label pixels in {foreground_hex}"
            );
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn compact_theme_shrinks_button_sizes_one_step() {
        // button.tsx's `compact:` classes: default h-8 (32px), sm h-7,
        // icon size-8. Sample at x=60 (mid-button, clear of the
        // rounded-md corner arcs and the drop shadow's spread): the
        // compact default button is 32px tall, the normal one 36px.
        let compact = capture_widget(
            move |_, app| {
                app.new(|cx| {
                    ButtonHost::new(Theme::light_compact(), ButtonVariant::Default, false, cx)
                })
            },
            size(px(120.0), px(60.0)),
        );
        assert_pixel_near(
            &compact,
            60,
            31,
            parse_hex("#303036"),
            2,
            "compact primary interior (32px tall)",
        );
        // y=33: below the compact h-8 — the drop shadow tints the page
        // background there, so assert "not primary" rather than an exact
        // color.
        assert!(
            pixel_rgb(&compact, 60, 33)[0] > 100,
            "compact default is 32px tall, not 36px: got {:?}",
            pixel_rgb(&compact, 60, 33)
        );
        let normal = capture_widget(
            move |_, app| {
                app.new(|cx| ButtonHost::new(Theme::light(), ButtonVariant::Default, false, cx))
            },
            size(px(120.0), px(60.0)),
        );
        assert_pixel_near(
            &normal,
            60,
            35,
            parse_hex("#303036"),
            2,
            "normal default is 36px tall",
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn navbar_button_keeps_its_normal_height_under_compact() {
        // HNavBarButton (components/layout.tsx:84-95): `compact:h-9` /
        // `compact:size-9` — navbar buttons opt out of the shrink, so the
        // navbar height stays constant while other buttons compact.
        let img = capture_widget(
            move |_, app| {
                app.new(|cx| {
                    let mut host =
                        ButtonHost::new(Theme::light_compact(), ButtonVariant::Default, false, cx);
                    host.navbar = true;
                    host
                })
            },
            size(px(120.0), px(60.0)),
        );
        // Solid primary at y=35 (x=60, mid-button): the compensated button
        // is still 36px tall under compact (an uncompacted one would end
        // at 32px).
        assert_pixel_near(
            &img,
            60,
            35,
            parse_hex("#303036"),
            2,
            "navbar button keeps h-9 under compact",
        );
    }

    /// Host view: one split pair over the page background — the kit
    /// chrome's pixel-contract harness.
    struct SplitPairHost {
        theme: &'static Theme,
    }

    impl Render for SplitPairHost {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            let main = Button::new("split-main", "Ok")
                .rounded_right_none()
                .build(self.theme)
                .w(px(100.0));
            let chevron = Button::icon_only("split-chevron")
                .variant(ButtonVariant::Success)
                .rounded_left_none()
                .build(self.theme)
                .w(px(80.0));
            div()
                .size_full()
                .bg(self.theme.colors.background)
                .child(split_pair(self.theme, main, chevron))
        }
    }

    /// The split-pair chrome's geometry — the geometry gate is
    /// allowlist-suppressed for these families, so this structural pixel
    /// cluster does the gating: the 1px `divide-x` divider lands exactly
    /// at the segment junction (main [0,100), divider [100,101),
    /// chevron [101,181); h-9 = 36px tall), the inner corners are
    /// squared, and the outer corners keep the `rounded-md` arc. Solid
    /// token areas assert exact equality (the test_support precedent);
    /// the junction-adjacent pixels carry the halves' tinted drop
    /// shadows, so the squared-corner probes assert darkness instead.
    #[cfg(target_os = "linux")]
    #[test]
    fn split_pair_chrome_geometry() {
        let theme = Theme::light();
        let (border, primary, success, background) = (
            parse_hex(&to_hex(theme.colors.border)),
            parse_hex(&to_hex(theme.colors.primary)),
            parse_hex(&to_hex(theme.colors.success)),
            parse_hex(&to_hex(theme.colors.background)),
        );
        let img = capture_widget(
            move |_, app| app.new(|_cx| SplitPairHost { theme }),
            size(px(240.0), px(80.0)),
        );
        // The divider lands exactly at the junction and spans the
        // pair's full height (the flex row stretches the slot wrapper).
        for y in [2, 18, 34] {
            assert_eq!(
                pixel_rgb(&img, 100, y),
                border,
                "the divider at the junction"
            );
        }
        // Each half's background reaches its side of the divider and
        // its width share: the pair is exactly 100 + 1 + 80 wide.
        assert_eq!(
            pixel_rgb(&img, 101, 18),
            success,
            "the chevron starts after the divider"
        );
        assert_eq!(
            pixel_rgb(&img, 178, 18),
            success,
            "the chevron reaches its 80px share"
        );
        assert_ne!(pixel_rgb(&img, 183, 18), success, "the pair stops at 181px");
        // The squared inner corners reach the top edge: a rounded
        // corner would leave the white page arc there instead of the
        // half's (shadow-tinted) background.
        assert!(
            pixel_rgb(&img, 99, 2)[0] < 120,
            "the main's inner corner is squared"
        );
        assert!(
            pixel_rgb(&img, 101, 2)[0] < 150,
            "the chevron's inner corner is squared"
        );
        // The outer corners keep the rounded-md arc, and below the pair
        // the page shows through: the chrome occupies only its own box.
        assert_ne!(pixel_rgb(&img, 1, 1), primary, "the outer corner arcs");
        assert_ne!(
            pixel_rgb(&img, 180, 1),
            success,
            "the chevron's outer corner arcs"
        );
        assert_eq!(
            pixel_rgb(&img, 50, 50),
            background,
            "the page shows through below"
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn destructive_button_paints_the_destructive_token_in_both_themes() {
        for dark in [false, true] {
            let theme = if dark { Theme::dark() } else { Theme::light() };
            let img = capture_widget(
                move |_, app| {
                    app.new(|cx| ButtonHost::new(theme, ButtonVariant::Destructive, false, cx))
                },
                size(px(120.0), px(60.0)),
            );
            assert_pixel_near(
                &img,
                4,
                18,
                parse_hex("#ef4444"),
                2,
                &format!("destructive background in dark={dark}"),
            );
        }
    }

    #[gpui::test]
    async fn click_and_keyboard_activation(cx: &mut TestAppContext) {
        let window = cx
            .add_window(|_, cx| ButtonHost::new(Theme::light(), ButtonVariant::Default, false, cx));
        cx.run_until_parked();

        // VisualTestContext clones the app context and targets this window,
        // so simulated mouse/keyboard events drive the widget directly.
        let mut cx = VisualTestContext::from_window(*window, cx);

        // Mouse click on the 36px-tall button anchored at the origin.
        cx.simulate_click(point(10.0, 18.0), Modifiers::default());
        cx.run_until_parked();
        assert_eq!(clicks_of(&window, &cx), 1, "mouse click must activate");

        // Focus, then Enter/Space: gpui fires the click on keyup like a
        // native <button>.
        let focus = cx
            .read_window(&window, |entity, cx| entity.read(cx).focus_handle.clone())
            .unwrap();
        cx.update(|window, app| {
            window.focus(&focus, app);
        });
        redraw_window(*window, &mut cx);
        simulate_key_press(*window, "enter", &mut cx);
        assert_eq!(clicks_of(&window, &cx), 2, "Enter must activate");

        simulate_key_press(*window, "space", &mut cx);
        assert_eq!(clicks_of(&window, &cx), 3, "Space must activate");
    }

    #[gpui::test]
    async fn disabled_button_is_inert(cx: &mut TestAppContext) {
        let window = cx
            .add_window(|_, cx| ButtonHost::new(Theme::light(), ButtonVariant::Default, true, cx));
        cx.run_until_parked();

        let mut cx = VisualTestContext::from_window(*window, cx);

        cx.simulate_click(point(10.0, 18.0), Modifiers::default());
        cx.run_until_parked();
        assert_eq!(clicks_of(&window, &cx), 0, "mouse click must not activate");

        // HTML disabled buttons leave the tab order; the kit drops the focus
        // handle with them, so keyboard activation is inert too.
        let focus = cx
            .read_window(&window, |entity, cx| entity.read(cx).focus_handle.clone())
            .unwrap();
        cx.update(|window, app| {
            window.focus(&focus, app);
        });
        redraw_window(*window, &mut cx);
        simulate_key_press(*window, "enter", &mut cx);
        assert_eq!(clicks_of(&window, &cx), 0, "Enter must not activate");
    }

    /// A full-bleed red icon: a 24-wide stroke over the whole viewBox, so
    /// every pixel of the rendered box is red at any size.
    const RED_SQUARE: &[u8] =
        b"<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24'><path d='M0 0h24v24H0z' fill='none' stroke='#ff0000' stroke-width='24'/></svg>";

    fn red_icon(size: gpui::Pixels) -> ButtonIcon {
        ButtonIcon::new(
            RED_SQUARE.to_vec(),
            size,
            gpui::Rgba {
                r: 1.0,
                g: 0.0,
                b: 0.0,
                a: 1.0,
            },
        )
    }

    /// Host view: an icon-only ghost button with a full-bleed icon.
    struct IconButtonHost {
        theme: &'static Theme,
    }

    impl IconButtonHost {
        fn new() -> Self {
            Self {
                theme: Theme::light(),
            }
        }
    }

    impl Render for IconButtonHost {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            div().size_full().bg(self.theme.colors.background).child(
                Button::icon_only("host-icon-button")
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Icon)
                    .icon(red_icon(self.theme.spacing.sp_5))
                    .build(self.theme),
            )
        }
    }

    /// Host view: a default-size ghost button with a leading icon and a
    /// label — the old UI's view-toggle button.
    struct LabeledIconButtonHost {
        theme: &'static Theme,
    }

    impl LabeledIconButtonHost {
        fn new() -> Self {
            Self {
                theme: Theme::light(),
            }
        }
    }

    impl Render for LabeledIconButtonHost {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            div().size_full().bg(self.theme.colors.background).child(
                Button::new("host-labeled-icon-button", "Go")
                    .variant(ButtonVariant::Ghost)
                    .icon(red_icon(self.theme.spacing.sp_5))
                    .build(self.theme),
            )
        }
    }

    /// Host view: the old UI's split-button chevron trigger — default
    /// variant, `pl-2 pr-2`, `rounded-l-none`, a 16px icon.
    struct ChevronButtonHost {
        theme: &'static Theme,
    }

    impl ChevronButtonHost {
        fn new() -> Self {
            Self {
                theme: Theme::light(),
            }
        }
    }

    impl Render for ChevronButtonHost {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            div().size_full().bg(self.theme.colors.background).child(
                Button::icon_only("host-chevron-button")
                    .px(self.theme.spacing.sp_2, self.theme.spacing.sp_2)
                    .rounded_left_none()
                    .icon(red_icon(self.theme.spacing.size_4))
                    .build(self.theme),
            )
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn icon_only_button_paints_its_icon_and_no_label() {
        let img = capture_widget(
            move |_, app| app.new(|_| IconButtonHost::new()),
            size(px(60.0), px(60.0)),
        );
        // The size-icon button is 36×36 at the origin; the 20px icon sits
        // centered, so its middle is fully red.
        assert_pixel_near(&img, 18, 18, parse_hex("#ff0000"), 2, "icon center");
        // Ghost is transparent: the corners stay the page background
        // (the light theme's `--background` is white).
        assert_pixel_near(&img, 2, 2, parse_hex("#ffffff"), 2, "ghost corner");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn leading_icon_sits_before_the_label() {
        let img = capture_widget(
            move |_, app| app.new(|_| LabeledIconButtonHost::new()),
            size(px(120.0), px(60.0)),
        );
        // Default size: px-4 (16px), then the 20px icon, gap-2 (8px),
        // label. (The headless capture measures the icon at x 36-55 on
        // the y=18 row; assert inside that span.)
        assert_pixel_near(&img, 40, 18, parse_hex("#ff0000"), 2, "leading icon");
        // Right of the icon only the label paints: dark glyph pixels,
        // and no icon red.
        let mut label_pixels = 0;
        let mut red_right = 0;
        for y in 0..img.height() {
            for x in 60..img.width() {
                let p = pixel_rgb(&img, x, y);
                if p[0] < 150 && p[1] < 150 && p[2] < 160 {
                    label_pixels += 1;
                }
                if p[0] > 200 && p[1] < 60 && p[2] < 60 {
                    red_right += 1;
                }
            }
        }
        assert!(label_pixels > 4, "expected label glyphs right of the icon");
        assert_eq!(red_right, 0, "no icon pixels may land in the label area");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn px_override_and_square_left_corner_apply() {
        let img = capture_widget(
            move |_, app| app.new(|_| ChevronButtonHost::new()),
            size(px(60.0), px(60.0)),
        );
        // pl-2 pr-2 (8px) + a 16px icon, default variant (primary).
        // Square left corners: the left edge paints primary at the top.
        assert_pixel_near(&img, 1, 1, parse_hex("#303036"), 2, "square left corner");
        // The icon paints inside the button (the headless capture's layout
        // metrics differ from the CSS box model, so assert the icon's
        // presence rather than an exact offset).
        let mut red = 0;
        for y in 0..img.height() {
            for x in 0..img.width() {
                let p = pixel_rgb(&img, x, y);
                if p[0] > 200 && p[1] < 60 && p[2] < 60 {
                    red += 1;
                }
            }
        }
        assert!(red > 50, "the icon must paint inside the button");
    }
}
