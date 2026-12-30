/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! Non-color design tokens: the spacing scale, corner radii, typography
//! sizes, shadow geometry, and effect constants the widget kit composes from.
//!
//! Sources, in order of authority:
//! - the old UI's Tailwind utility classes (spacing `h-9`, `px-4`, `gap-2`,
//!   radii `rounded-md`, text `text-sm`, shadows `shadow-sm`/`shadow-md`/
//!   `shadow-2xl`) — Tailwind's default scale at a 16px root font size;
//! - `--radius: 0.75rem` and the derived `--radius-md/-sm` in globals.css;
//! - react-toastify v11's default geometry (the old UI customizes colors but
//!   explicitly not sizes: `/* size and fonts are not customized */`).
//!
//! These values are theme-independent: light and dark differ only in
//! [`crate::theme::palette::ColorPalette`].

use gpui::{Pixels, point, px};

/// The Tailwind spacing scale (0.25rem units at a 16px root) plus the
/// component-specific distances the old UI's widgets use. Field names mirror
/// the Tailwind class they come from (`px_4` ↔ `px-4`, `h_9` ↔ `h-9`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spacing {
    /// `0.5` — 2px
    pub sp_0_5: Pixels,
    /// `1` — 4px (gap-1, px-1, py-1, p-1)
    pub sp_1: Pixels,
    /// `1.5` — 6px (gap-1.5, py-1.5, px-1.5)
    pub sp_1_5: Pixels,
    /// `2` — 8px (gap-2, px-2, py-2, p-2)
    pub sp_2: Pixels,
    /// `2.5` — 10px (px-2.5, pe-2.5)
    pub sp_2_5: Pixels,
    /// `3` — 12px (gap-3, px-3, py-3, p-3)
    pub sp_3: Pixels,
    /// `4` — 16px (gap-4, px-4, py-4, p-4)
    pub sp_4: Pixels,
    /// `5` — 20px
    pub sp_5: Pixels,
    /// `6` — 24px (px-6, gap-6)
    pub sp_6: Pixels,
    /// `8` — 32px
    pub sp_8: Pixels,
    /// `h-5` — 20px (button size xs / icon-xs compact)
    pub h_5: Pixels,
    /// `h-6` — 24px (button size xs/icon-xs, compact default)
    pub h_6: Pixels,
    /// `h-7` — 28px (button size sm compact)
    pub h_7: Pixels,
    /// `h-8` — 32px (button size sm/icon-sm)
    pub h_8: Pixels,
    /// `h-9` — 36px (button default/icon; input height)
    pub h_9: Pixels,
    /// `h-10` — 40px (button lg/icon-lg)
    pub h_10: Pixels,
    /// `h-4` — 16px (checkbox size, progress track height)
    pub h_4: Pixels,
    /// `h-px` — 1px (separator, progress-free hairlines)
    pub h_px: Pixels,

    /// `size-2` — 8px (radio indicator dot)
    pub size_2: Pixels,

    /// `size-3` — 12px (xs button icon)
    pub size_3: Pixels,
    /// `size-3.5` — 14px (checkbox check indicator)
    pub size_3_5: Pixels,
    /// `size-4` — 16px (button/menu icon)
    pub size_4: Pixels,

    /// `ring-[3px]` — the focus ring width (button/input/checkbox
    /// `focus-visible:ring-[3px]`).
    pub ring_width: Pixels,

    /// `max-w-3xl` — 768px (dialog content max width)
    pub max_w_3xl: Pixels,
    /// `min-w-[8rem]` — 128px (dropdown menu content min width)
    pub min_w_8rem: Pixels,
    /// `min-w-[12.5rem]` — 200px (select trigger min width)
    pub select_trigger_min_w: Pixels,
    /// Dropdown content `sideOffset = 4`.
    pub menu_side_offset: Pixels,

    // --- react-toastify v11 defaults (old UI does not customize sizes) ---
    /// `--toastify-toast-width` (desktop) — 320px
    pub toast_width: Pixels,
    /// `--toastify-toast-min-height` — 64px
    pub toast_min_height: Pixels,
    /// `--toastify-toast-padding` — 14px
    pub toast_padding: Pixels,
    /// `--toastify-toast-offset` — 16px (container edge offset)
    pub toast_offset: Pixels,
    /// `.Toastify__toast` margin-bottom `1rem` — 16px (stack gap)
    pub toast_stack_gap: Pixels,
    /// `.Toastify__progress-bar--wrp` height — 5px
    pub toast_progress_height: Pixels,
    /// `.Toastify__toast-icon` width — 22px
    pub toast_icon_width: Pixels,
    /// `.Toastify__toast-icon` margin-inline-end — 10px
    pub toast_icon_margin: Pixels,
    /// `.Toastify__close-button` inset (top/right) — 6px
    pub toast_close_inset: Pixels,
    /// `.Toastify__close-button > svg` — 14×16px
    pub toast_close_width: Pixels,
    pub toast_close_height: Pixels,
}

impl Spacing {
    pub const fn new() -> Self {
        Self {
            sp_0_5: px(2.0),
            sp_1: px(4.0),
            sp_1_5: px(6.0),
            sp_2: px(8.0),
            sp_2_5: px(10.0),
            sp_3: px(12.0),
            sp_4: px(16.0),
            sp_5: px(20.0),
            sp_6: px(24.0),
            sp_8: px(32.0),
            h_5: px(20.0),
            h_6: px(24.0),
            h_7: px(28.0),
            h_8: px(32.0),
            h_9: px(36.0),
            h_10: px(40.0),
            h_4: px(16.0),
            h_px: px(1.0),
            size_2: px(8.0),
            size_3: px(12.0),
            size_3_5: px(14.0),
            size_4: px(16.0),
            ring_width: px(3.0),
            max_w_3xl: px(768.0),
            min_w_8rem: px(128.0),
            menu_side_offset: px(4.0),
            select_trigger_min_w: px(200.0),
            toast_width: px(320.0),
            toast_min_height: px(64.0),
            toast_padding: px(14.0),
            toast_offset: px(16.0),
            toast_stack_gap: px(16.0),
            toast_progress_height: px(5.0),
            toast_icon_width: px(22.0),
            toast_icon_margin: px(10.0),
            toast_close_inset: px(6.0),
            toast_close_width: px(14.0),
            toast_close_height: px(16.0),
        }
    }
}

impl Default for Spacing {
    fn default() -> Self {
        Self::new()
    }
}

/// Corner radii. `--radius: 0.75rem` (12px at a 16px root) with the derived
/// `--radius-md: calc(var(--radius) - 2px)` and `--radius-sm:
/// calc(var(--radius) - 4px)` from globals.css, plus the one-off radii the
/// old UI's components use.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Radii {
    /// `--radius` / `rounded-lg` — 12px (dialog panel)
    pub lg: Pixels,
    /// `--radius-md` / `rounded-md` — 10px (buttons, menu content, inputs)
    pub md: Pixels,
    /// `--radius-sm` / `rounded-sm` — 8px (menu items)
    pub sm: Pixels,
    /// `rounded-[4px]` — 4px (checkbox)
    pub checkbox: Pixels,
    /// `--toastify-toast-bd-radius` — 6px (toasts)
    pub toast: Pixels,
    /// `rounded-full` — effectively infinite (progress track, pills)
    pub full: Pixels,
}

impl Radii {
    pub const fn new() -> Self {
        Self {
            lg: px(12.0),
            md: px(10.0),
            sm: px(8.0),
            checkbox: px(4.0),
            toast: px(6.0),
            full: px(9999.0),
        }
    }
}

impl Default for Radii {
    fn default() -> Self {
        Self::new()
    }
}

/// Typography sizes (Tailwind text scale at a 16px root). The old UI uses
/// system-ui everywhere; family selection lives with the text system
/// (spec decision #6), sizes live here.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Typography {
    /// `text-xs` — 12px
    pub xs: Pixels,
    /// `text-sm` — 14px (buttons, menu items, labels)
    pub sm: Pixels,
    /// `text-base` — 16px (inputs at md+)
    pub base: Pixels,
    /// `text-lg` — 18px (h3)
    pub lg: Pixels,
    /// `text-xl` — 20px (h2)
    pub xl: Pixels,
    /// `text-2xl` — 24px (h1, dialog title)
    pub x2l: Pixels,
}

impl Typography {
    pub const fn new() -> Self {
        Self {
            xs: px(12.0),
            sm: px(14.0),
            base: px(16.0),
            lg: px(18.0),
            xl: px(20.0),
            x2l: px(24.0),
        }
    }

    /// The Tailwind line-height bundle: `text-base` 16/24, `text-sm` 14/20,
    /// `text-xs` 12/16, `text-xl` 20/28. gpui's default line height (1.618×)
    /// would grow every content-driven box past the old UI's measured
    /// geometry.
    pub fn line_base(&self) -> Pixels {
        px(self.base.as_f32() * 1.5)
    }

    pub fn line_sm(&self) -> Pixels {
        px(self.sm.as_f32() * (20.0 / 14.0))
    }

    pub fn line_lg(&self) -> Pixels {
        px(self.lg.as_f32() * (28.0 / 18.0))
    }

    pub fn line_xs(&self) -> Pixels {
        px(self.xs.as_f32() * (16.0 / 12.0))
    }

    pub fn line_xl(&self) -> Pixels {
        px(self.xl.as_f32() * (28.0 / 20.0))
    }
}

impl Default for Typography {
    fn default() -> Self {
        Self::new()
    }
}

/// Shadow geometry, without color: widgets compose the color from palette
/// tokens (`shadow-primary/50`, the toast shadow override, `shadow-2xl`).
/// Offsets/blurs are Tailwind v4's `shadow-sm`/`shadow-md`/`shadow-2xl`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShadowGeom {
    pub offset: gpui::Point<Pixels>,
    pub blur: Pixels,
    pub spread: Pixels,
}

/// The shadow tokens the old UI's components use.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shadows {
    /// `shadow-xs` — card (`0 1px 2px 0`).
    pub xs: ShadowGeom,
    /// `shadow-sm` — button resting shadow (`0 1px 3px 0`).
    pub sm: ShadowGeom,
    /// `shadow-md` — button hover shadow, dropdown menu content
    /// (`0 4px 6px -1px`).
    pub md: ShadowGeom,
    /// `shadow-2xl` — dialog panel (`0 25px 50px -12px`).
    pub x2l: ShadowGeom,
    /// The old UI's toast shadow override: `0 4px 12px`, colored with
    /// `derived_toast_shadow` (`--primary` at 5%).
    pub toast: ShadowGeom,
}

impl Shadows {
    pub const fn new() -> Self {
        Self {
            xs: ShadowGeom {
                offset: point(px(0.0), px(1.0)),
                blur: px(2.0),
                spread: px(0.0),
            },
            sm: ShadowGeom {
                offset: point(px(0.0), px(1.0)),
                blur: px(3.0),
                spread: px(0.0),
            },
            md: ShadowGeom {
                offset: point(px(0.0), px(4.0)),
                blur: px(6.0),
                spread: px(-1.0),
            },
            x2l: ShadowGeom {
                offset: point(px(0.0), px(25.0)),
                blur: px(50.0),
                spread: px(-12.0),
            },
            toast: ShadowGeom {
                offset: point(px(0.0), px(4.0)),
                blur: px(12.0),
                spread: px(0.0),
            },
        }
    }
}

impl Default for Shadows {
    fn default() -> Self {
        Self::new()
    }
}

/// Effect constants that are not colors but belong to the token system:
/// the alpha factors the old UI's Tailwind utilities apply on top of palette
/// colors, and the disabled opacity. Each field cites the utility it comes
/// from, so widgets never carry a bare numeric literal.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Effects {
    /// `disabled:opacity-50` — buttons, inputs, checkboxes, menu items.
    pub disabled_opacity: f32,
    /// `hover:bg-primary/90` (and the same /90 on destructive/warning/info/
    /// success solid buttons).
    pub hover_solid_alpha: f32,
    /// `hover:bg-secondary/80`.
    pub hover_secondary_alpha: f32,
    /// `dark:hover:bg-accent/50` — ghost buttons in dark mode.
    pub hover_ghost_dark_alpha: f32,
    /// `hover:bg-destructive/10` — ghost-destructive button hover.
    pub hover_destructive_ghost_alpha: f32,
    /// `hover:text-success/70` — outline-success hover text.
    pub hover_text_soft_alpha: f32,
    /// `hover:border-success/70` — outline-success hover border.
    pub hover_border_soft_alpha: f32,
    /// `dark:bg-input/30` — dark-theme input-surface fill (unchecked
    /// checkbox, select trigger).
    pub input_dark_bg_alpha: f32,
    /// `dark:hover:bg-input/50` — dark-theme input-surface hover.
    pub input_dark_hover_alpha: f32,
    /// `shadow-<color>/50` — solid-button resting/hover shadow tint alpha.
    pub button_shadow_alpha: f32,
    /// `bg-secondary/50` — the hidden-packages disclosure row's fill.
    pub hidden_row_bg_alpha: f32,
    /// `hover:bg-secondary/70` — the disclosure row's hover fill.
    pub hidden_row_hover_bg_alpha: f32,
    /// `bg-secondary/30` — the table's even-row zebra fill.
    pub zebra_row_bg_alpha: f32,
    /// `opacity-50` — uninstalled rows and the package-id text.
    pub row_muted_opacity: f32,
    /// `text-muted-foreground/70` — the version trigger's "none" text.
    pub muted_text_alpha: f32,
    /// The version trigger's border tint: the old trigger's `border-input`
    /// rendered at half the `border` palette color.
    pub soft_border_alpha: f32,
    /// Animated progress-bar layer opacity: `.Toastify__progress-bar`
    /// (0.7) over the kind color, or the rainbow gradient on normal
    /// toasts.
    pub toast_progress_bar_alpha: f32,
    /// Progress-trail layer opacity: `.Toastify__progress-bar--bg`
    /// (0.2) over the same color.
    pub toast_progress_trail_alpha: f32,
    /// `.Toastify__close-button--light` opacity — 0.3, hover/focus 1.
    pub toast_close_opacity: f32,
    pub toast_close_opacity_hover: f32,
}

impl Effects {
    pub const fn new() -> Self {
        Self {
            disabled_opacity: 0.5,
            hover_solid_alpha: 0.9,
            hover_secondary_alpha: 0.8,
            hover_ghost_dark_alpha: 0.5,
            hover_destructive_ghost_alpha: 0.1,
            hover_text_soft_alpha: 0.7,
            hover_border_soft_alpha: 0.7,
            input_dark_bg_alpha: 0.3,
            input_dark_hover_alpha: 0.5,
            button_shadow_alpha: 0.5,
            hidden_row_bg_alpha: 0.5,
            hidden_row_hover_bg_alpha: 0.7,
            zebra_row_bg_alpha: 0.3,
            row_muted_opacity: 0.5,
            muted_text_alpha: 0.7,
            soft_border_alpha: 0.5,
            toast_progress_bar_alpha: 0.7,
            toast_progress_trail_alpha: 0.2,
            toast_close_opacity: 0.3,
            toast_close_opacity_hover: 1.0,
        }
    }
}

impl Default for Effects {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spacing_mirrors_the_tailwind_scale() {
        let s = Spacing::new();
        // Tailwind default unit = 0.25rem = 4px at a 16px root.
        assert_eq!(s.sp_1, px(4.0));
        assert_eq!(s.sp_2, px(8.0));
        assert_eq!(s.sp_4, px(16.0));
        assert_eq!(s.h_9, px(36.0));
        assert_eq!(s.h_4, px(16.0));
        assert_eq!(s.ring_width, px(3.0));
        assert_eq!(s.max_w_3xl, px(768.0));
        assert_eq!(s.min_w_8rem, px(128.0));
    }

    #[test]
    fn radii_derive_from_the_radius_variable() {
        let r = Radii::new();
        // --radius: 0.75rem = 12px; md = radius - 2px; sm = radius - 4px.
        assert_eq!(r.lg, px(12.0));
        assert_eq!(r.md, r.lg - px(2.0));
        assert_eq!(r.sm, r.lg - px(4.0));
        assert_eq!(r.checkbox, px(4.0));
    }

    #[test]
    fn typography_mirrors_the_tailwind_text_scale() {
        let t = Typography::new();
        assert_eq!(t.xs, px(12.0));
        assert_eq!(t.sm, px(14.0));
        assert_eq!(t.base, px(16.0));
        assert_eq!(t.lg, px(18.0));
        assert_eq!(t.xl, px(20.0));
        assert_eq!(t.x2l, px(24.0));
    }
}
