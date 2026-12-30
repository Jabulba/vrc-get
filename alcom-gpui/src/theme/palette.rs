/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! The semantic color palette: a typed mirror of the old UI's shadcn/zinc
//! CSS variables (`vrc-get-gui/app/globals.css`, `:root` and `.dark`).
//!
//! Every field carries the exact value the browser resolves from the CSS
//! variable. HSL tokens go through gpui's own [`Hsla`] → [`Rgba`] conversion
//! (the same standard algorithm the CSS spec defines); the two OKLCH tokens
//! (`--muted-foreground` in both themes) are achromatic and resolve through
//! [`oklch_achromatic`]. The full mapping — token ↔ CSS variable ↔ source
//! value ↔ resolved RGB, both themes — is documented in
//! `alcom-gpui/docs/theme-tokens.md`.

use gpui::{Rgba, hsla};

/// One resolved value of the old UI's color tokens, light and dark.
///
/// Field names mirror the CSS variable names (`background` ↔ `--background`,
/// `primary_foreground` ↔ `--primary-foreground`) so the mapping to
/// `globals.css` is mechanical. The `derived_*` fields at the bottom are not
/// CSS variables: they are the alpha variants and constant overlays the old
/// UI expresses through Tailwind utilities (e.g. `ring-ring/50`, `bg-black/80`),
/// resolved here so widgets never hardcode a color or an alpha.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColorPalette {
    // --- CSS variables (globals.css :root / .dark) ---
    /// `--background`
    pub background: Rgba,
    /// `--background-start` (window background gradient start)
    pub background_start: Rgba,
    /// `--background-end` (window background gradient end)
    pub background_end: Rgba,
    /// `--foreground`
    pub foreground: Rgba,
    /// `--card`
    pub card: Rgba,
    /// `--card-foreground`
    pub card_foreground: Rgba,
    pub loading_text: Rgba,
    /// `--popover`
    pub popover: Rgba,
    /// `--popover-foreground`
    pub popover_foreground: Rgba,
    /// `--primary`
    pub primary: Rgba,
    /// `--primary-foreground`
    pub primary_foreground: Rgba,
    /// `--secondary`
    pub secondary: Rgba,
    /// `--secondary-foreground`
    pub secondary_foreground: Rgba,
    /// `--muted`
    pub muted: Rgba,
    /// `--muted-foreground`
    pub muted_foreground: Rgba,
    /// `--accent`
    pub accent: Rgba,
    /// `--accent-foreground`
    pub accent_foreground: Rgba,
    /// `--info`
    pub info: Rgba,
    /// `--info-foreground`
    pub info_foreground: Rgba,
    /// `--success`
    pub success: Rgba,
    /// `--success-foreground`
    pub success_foreground: Rgba,
    /// `--warning`
    pub warning: Rgba,
    /// `--warning-foreground`
    pub warning_foreground: Rgba,
    /// `--destructive`
    pub destructive: Rgba,
    /// `--destructive-foreground`
    pub destructive_foreground: Rgba,
    /// `--border`
    pub border: Rgba,
    /// `--input`
    pub input: Rgba,
    /// `--ring`
    pub ring: Rgba,

    // --- Derived (alpha variants / constants from Tailwind utilities) ---
    /// Dialog overlay: `bg-black/80` (identical in both themes).
    pub derived_overlay: Rgba,
    /// Dialog panel shadow: `shadow-2xl` = `rgb(0 0 0 / 0.25)` (identical).
    pub derived_dialog_shadow: Rgba,
    /// Default focus ring: `ring-ring/50` on `--ring` (button/input/checkbox
    /// `focus-visible:ring-[3px]`).
    pub derived_focus_ring: Rgba,
    /// Destructive focus ring: `ring-destructive/20` (light) and
    /// `ring-destructive/40` (dark) — the old UI overrides the default ring
    /// for destructive controls.
    pub derived_focus_ring_destructive: Rgba,
    /// Destructive menu-item focus background: `focus:bg-destructive/10`
    /// (light) / `dark:focus:bg-destructive/20` (dropdown-menu items).
    pub derived_menu_destructive_focus: Rgba,
    /// Toast shadow: the old UI overrides toastify's shadow with
    /// `0 4px 12px color-mix(in srgb, var(--primary) 5%, transparent)`.
    pub derived_toast_shadow: Rgba,
    /// Tailwind's default shadow color, for controls that use plain
    /// `shadow-sm`/`shadow-md` (dropdown menu content, active tab):
    /// `rgb(0 0 0 / 0.1)` (identical in both themes).
    pub derived_default_shadow: Rgba,
    /// `shadow-xs` color — `rgb(0 0 0 / 0.05)` (card shadows; identical).
    pub derived_shadow_xs: Rgba,
    /// Info-toast icon and progress color — toastify's default
    /// `--toastify-color-info` `#3498db`; the old UI's override block
    /// leaves it commented out, so the library default stands.
    pub toast_info: Rgba,
    /// Warning-toast icon and progress color — toastify's default
    /// `--toastify-color-warning` `#f1c40f`; likewise not overridden.
    pub toast_warning: Rgba,
    /// Normal-toast progress-bar gradient stops: toastify's default
    /// `--toastify-color-progress-light` rainbow (`to right`). The old
    /// UI does not override it; identical in both themes.
    pub toast_progress_stop_1: Rgba,
    pub toast_progress_stop_2: Rgba,
    pub toast_progress_stop_3: Rgba,
    pub toast_progress_stop_4: Rgba,
    pub toast_progress_stop_5: Rgba,
    pub toast_progress_stop_6: Rgba,
}

/// Colors identical in both themes, shared by [`ColorPalette::light`] and
/// [`ColorPalette::dark`]: react-toastify's own palette (the old UI's
/// `globals.css` overrides never branch on theme for these) plus the
/// black-alpha derived values the old UI shares across themes. Keeping
/// them in consts lands a library-default change in exactly one place.
const DERIVED_OVERLAY: Rgba = Rgba {
    r: 0.0,
    g: 0.0,
    b: 0.0,
    a: 0.8,
};
const DERIVED_DIALOG_SHADOW: Rgba = Rgba {
    r: 0.0,
    g: 0.0,
    b: 0.0,
    a: 0.25,
};
const DERIVED_DEFAULT_SHADOW: Rgba = Rgba {
    r: 0.0,
    g: 0.0,
    b: 0.0,
    a: 0.1,
};
const DERIVED_SHADOW_XS: Rgba = Rgba {
    r: 0.0,
    g: 0.0,
    b: 0.0,
    a: 0.05,
};
const TOAST_INFO: Rgba = Rgba {
    r: 52.0 / 255.0,
    g: 152.0 / 255.0,
    b: 219.0 / 255.0,
    a: 1.0,
};
const TOAST_WARNING: Rgba = Rgba {
    r: 241.0 / 255.0,
    g: 196.0 / 255.0,
    b: 15.0 / 255.0,
    a: 1.0,
};
const TOAST_PROGRESS_STOP_1: Rgba = Rgba {
    r: 76.0 / 255.0,
    g: 217.0 / 255.0,
    b: 100.0 / 255.0,
    a: 1.0,
};
const TOAST_PROGRESS_STOP_2: Rgba = Rgba {
    r: 90.0 / 255.0,
    g: 200.0 / 255.0,
    b: 250.0 / 255.0,
    a: 1.0,
};
const TOAST_PROGRESS_STOP_3: Rgba = Rgba {
    r: 0.0 / 255.0,
    g: 122.0 / 255.0,
    b: 1.0,
    a: 1.0,
};
const TOAST_PROGRESS_STOP_4: Rgba = Rgba {
    r: 52.0 / 255.0,
    g: 170.0 / 255.0,
    b: 220.0 / 255.0,
    a: 1.0,
};
const TOAST_PROGRESS_STOP_5: Rgba = Rgba {
    r: 88.0 / 255.0,
    g: 86.0 / 255.0,
    b: 214.0 / 255.0,
    a: 1.0,
};
const TOAST_PROGRESS_STOP_6: Rgba = Rgba {
    r: 1.0,
    g: 45.0 / 255.0,
    b: 85.0 / 255.0,
    a: 1.0,
};

impl ColorPalette {
    /// The light theme: `globals.css` `:root`.
    pub fn light() -> Self {
        let ring = css_hsl(240.0, 5.9, 10.0);
        let destructive = css_hsl(0.0, 84.2, 60.2);
        let primary = css_hsl(240.0, 5.9, 20.0);
        Self {
            background: css_hsl(0.0, 0.0, 100.0),
            background_start: css_hsl(190.0, 7.89, 85.1),
            background_end: css_hsl(0.0, 0.0, 100.0),
            foreground: css_hsl(240.0, 10.0, 20.0),
            card: css_hsl(0.0, 0.0, 100.0),
            card_foreground: css_hsl(240.0, 10.0, 35.0),
            loading_text: gpui::rgb(0x374151),
            popover: css_hsl(0.0, 0.0, 100.0),
            popover_foreground: css_hsl(240.0, 10.0, 20.0),
            primary,
            primary_foreground: css_hsl(0.0, 0.0, 98.0),
            secondary: css_hsl(240.0, 4.8, 95.9),
            secondary_foreground: css_hsl(240.0, 5.9, 10.0),
            muted: css_hsl(240.0, 4.8, 95.9),
            muted_foreground: oklch_achromatic(0.556),
            accent: css_hsl(240.0, 4.8, 95.9),
            accent_foreground: css_hsl(240.0, 5.9, 30.0),
            info: css_hsl(207.0, 90.0, 54.0),
            info_foreground: css_hsl(210.0, 40.0, 98.0),
            success: css_hsl(122.0, 39.0, 49.0),
            success_foreground: css_hsl(210.0, 40.0, 98.0),
            warning: css_hsl(52.15, 100.0, 46.47),
            warning_foreground: css_hsl(240.0, 10.0, 13.0),
            destructive,
            destructive_foreground: css_hsl(0.0, 0.0, 98.0),
            border: css_hsl(240.0, 5.9, 90.0),
            input: css_hsl(240.0, 5.9, 90.0),
            ring,

            derived_overlay: DERIVED_OVERLAY,
            derived_dialog_shadow: DERIVED_DIALOG_SHADOW,
            derived_focus_ring: ring.opacity(0.5),
            derived_focus_ring_destructive: destructive.opacity(0.2),
            derived_menu_destructive_focus: destructive.opacity(0.1),
            derived_toast_shadow: primary.opacity(0.05),
            derived_default_shadow: DERIVED_DEFAULT_SHADOW,
            derived_shadow_xs: DERIVED_SHADOW_XS,
            toast_info: TOAST_INFO,
            toast_warning: TOAST_WARNING,
            toast_progress_stop_1: TOAST_PROGRESS_STOP_1,
            toast_progress_stop_2: TOAST_PROGRESS_STOP_2,
            toast_progress_stop_3: TOAST_PROGRESS_STOP_3,
            toast_progress_stop_4: TOAST_PROGRESS_STOP_4,
            toast_progress_stop_5: TOAST_PROGRESS_STOP_5,
            toast_progress_stop_6: TOAST_PROGRESS_STOP_6,
        }
    }

    /// The dark theme: `globals.css` `.dark` (and `.system` under
    /// `prefers-color-scheme: dark`, which carries identical values).
    pub fn dark() -> Self {
        // `.dark` intermediates: --bg-color, --fg-color, --secondary-bg,
        // --primary-fg.
        let bg_color = css_hsl(240.0, 10.0, 13.0);
        let fg_color = css_hsl(240.0, 10.0, 85.0);
        let secondary_bg = css_hsl(240.0, 3.7, 19.0);
        let primary_fg = css_hsl(240.0, 5.9, 15.0);
        let ring = css_hsl(240.0, 4.9, 83.9);
        let destructive = css_hsl(0.0, 84.2, 60.2);

        Self {
            background: bg_color,
            background_start: css_hsl(0.0, 0.0, 3.0),
            background_end: css_hsl(10.0, 8.0, 15.0),
            foreground: fg_color,
            card: bg_color,
            card_foreground: fg_color,
            loading_text: gpui::rgb(0x374151),
            popover: bg_color,
            popover_foreground: fg_color,
            primary: fg_color,
            primary_foreground: primary_fg,
            secondary: secondary_bg,
            secondary_foreground: fg_color,
            muted: secondary_bg,
            muted_foreground: oklch_achromatic(0.708),
            accent: secondary_bg,
            accent_foreground: fg_color,
            info: css_hsl(207.0, 90.0, 54.0),
            info_foreground: css_hsl(210.0, 40.0, 90.0),
            success: css_hsl(122.0, 39.0, 49.0),
            success_foreground: css_hsl(210.0, 40.0, 90.0),
            warning: css_hsl(52.15, 100.0, 46.47),
            warning_foreground: css_hsl(240.0, 10.0, 13.0),
            destructive,
            destructive_foreground: fg_color,
            border: secondary_bg,
            input: secondary_bg,
            ring,

            derived_overlay: DERIVED_OVERLAY,
            derived_dialog_shadow: DERIVED_DIALOG_SHADOW,
            derived_focus_ring: ring.opacity(0.5),
            derived_focus_ring_destructive: destructive.opacity(0.4),
            derived_menu_destructive_focus: destructive.opacity(0.2),
            derived_toast_shadow: fg_color.opacity(0.05),
            derived_default_shadow: DERIVED_DEFAULT_SHADOW,
            derived_shadow_xs: DERIVED_SHADOW_XS,
            toast_info: TOAST_INFO,
            toast_warning: TOAST_WARNING,
            toast_progress_stop_1: TOAST_PROGRESS_STOP_1,
            toast_progress_stop_2: TOAST_PROGRESS_STOP_2,
            toast_progress_stop_3: TOAST_PROGRESS_STOP_3,
            toast_progress_stop_4: TOAST_PROGRESS_STOP_4,
            toast_progress_stop_5: TOAST_PROGRESS_STOP_5,
            toast_progress_stop_6: TOAST_PROGRESS_STOP_6,
        }
    }
}

/// Resolves a CSS `hsl(H S% L%)` token the way the browser does.
///
/// gpui's [`hsla`] stores hue normalized to `0..=1` (its `Display` multiplies
/// by 360), so the degree value is divided here.
fn css_hsl(h_deg: f32, s_pct: f32, l_pct: f32) -> Rgba {
    Rgba::from(hsla(h_deg / 360.0, s_pct / 100.0, l_pct / 100.0, 1.0))
}

/// Resolves an achromatic OKLCH (`oklch(L 0 0)`) token to sRGB.
///
/// Both `--muted-foreground` tokens are achromatic (zero chroma), which keeps
/// the conversion exact without the full OKLab matrix: with `a = b = 0` the
/// intermediate values collapse to `l = m = s = L³`, and the OKLab→sRGB
/// matrix maps `(1,1,1)` to `(1,1,1)` (white), so every linear channel is
/// `L³`. The linear value then goes through the standard sRGB transfer
/// function. Achromatic-only by construction; chromatic OKLCH tokens would
/// need the full matrix (none exist in the old UI's palette).
fn oklch_achromatic(l: f32) -> Rgba {
    let linear = l * l * l;
    let to_srgb = |c: f32| {
        if c <= 0.0031308 {
            12.92 * c
        } else {
            1.055 * c.powf(1.0 / 2.4) - 0.055
        }
    };
    let v = to_srgb(linear);
    Rgba {
        r: v,
        g: v,
        b: v,
        a: 1.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Quantizes one channel the way a browser paints it (round to nearest).
    fn u8_of(v: f32) -> u8 {
        (v * 255.0).round() as u8
    }

    fn hex(c: &Rgba) -> String {
        format!("#{:02x}{:02x}{:02x}", u8_of(c.r), u8_of(c.g), u8_of(c.b))
    }

    /// Golden values: the CSS source values resolved independently (Python
    /// `colorsys.hls_to_rgb` for the HSL tokens, the sRGB transfer function
    /// over `L³` for the achromatic OKLCH tokens — cross-checked against
    /// Tailwind v4's published neutral-500 `#737373` anchor for
    /// `oklch(0.556 0 0)`). gpui quantizes with truncation at the `Rgba→u32`
    /// boundary, so channels are compared with a ±1 tolerance.
    const LIGHT_GOLDEN: &[(&str, &str)] = &[
        ("background", "#ffffff"),
        ("background_start", "#d6dbdc"),
        ("background_end", "#ffffff"),
        ("foreground", "#2e2e38"),
        ("card", "#ffffff"),
        ("card_foreground", "#505062"),
        ("popover", "#ffffff"),
        ("popover_foreground", "#2e2e38"),
        ("primary", "#303036"),
        ("primary_foreground", "#fafafa"),
        ("secondary", "#f4f4f5"),
        ("secondary_foreground", "#18181b"),
        ("muted", "#f4f4f5"),
        ("muted_foreground", "#737373"),
        ("accent", "#f4f4f5"),
        ("accent_foreground", "#484851"),
        ("info", "#2094f3"),
        ("info_foreground", "#f8fafc"),
        ("success", "#4cae4f"),
        ("success_foreground", "#f8fafc"),
        ("warning", "#edce00"),
        ("warning_foreground", "#1e1e24"),
        ("destructive", "#ef4444"),
        ("destructive_foreground", "#fafafa"),
        ("border", "#e4e4e7"),
        ("input", "#e4e4e7"),
        ("ring", "#18181b"),
    ];

    const DARK_GOLDEN: &[(&str, &str)] = &[
        ("background", "#1e1e24"),
        ("background_start", "#080808"),
        ("background_end", "#292423"),
        ("foreground", "#d5d5dd"),
        ("card", "#1e1e24"),
        ("card_foreground", "#d5d5dd"),
        ("popover", "#1e1e24"),
        ("popover_foreground", "#d5d5dd"),
        ("primary", "#d5d5dd"),
        ("primary_foreground", "#242429"),
        ("secondary", "#2f2f32"),
        ("secondary_foreground", "#d5d5dd"),
        ("muted", "#2f2f32"),
        ("muted_foreground", "#a1a1a1"),
        ("accent", "#2f2f32"),
        ("accent_foreground", "#d5d5dd"),
        ("info", "#2094f3"),
        ("info_foreground", "#dbe6f0"),
        ("success", "#4cae4f"),
        ("success_foreground", "#dbe6f0"),
        ("warning", "#edce00"),
        ("warning_foreground", "#1e1e24"),
        ("destructive", "#ef4444"),
        ("destructive_foreground", "#d5d5dd"),
        ("border", "#2f2f32"),
        ("input", "#2f2f32"),
        ("ring", "#d4d4d8"),
    ];

    fn parse_hex(s: &str) -> (u8, u8, u8) {
        let s = s.strip_prefix('#').unwrap();
        (
            u8::from_str_radix(&s[0..2], 16).unwrap(),
            u8::from_str_radix(&s[2..4], 16).unwrap(),
            u8::from_str_radix(&s[4..6], 16).unwrap(),
        )
    }

    fn assert_matches_golden(palette: &ColorPalette, golden: &[(&str, &str)]) {
        // Every golden entry must exist as a palette field with the same name.
        let fields: Vec<(&str, &Rgba)> = vec![
            ("background", &palette.background),
            ("background_start", &palette.background_start),
            ("background_end", &palette.background_end),
            ("foreground", &palette.foreground),
            ("card", &palette.card),
            ("card_foreground", &palette.card_foreground),
            ("popover", &palette.popover),
            ("popover_foreground", &palette.popover_foreground),
            ("primary", &palette.primary),
            ("primary_foreground", &palette.primary_foreground),
            ("secondary", &palette.secondary),
            ("secondary_foreground", &palette.secondary_foreground),
            ("muted", &palette.muted),
            ("muted_foreground", &palette.muted_foreground),
            ("accent", &palette.accent),
            ("accent_foreground", &palette.accent_foreground),
            ("info", &palette.info),
            ("info_foreground", &palette.info_foreground),
            ("success", &palette.success),
            ("success_foreground", &palette.success_foreground),
            ("warning", &palette.warning),
            ("warning_foreground", &palette.warning_foreground),
            ("destructive", &palette.destructive),
            ("destructive_foreground", &palette.destructive_foreground),
            ("border", &palette.border),
            ("input", &palette.input),
            ("ring", &palette.ring),
        ];
        assert_eq!(
            fields.len(),
            golden.len(),
            "the golden table must cover every CSS-variable token"
        );
        for (name, expected) in golden {
            let actual = fields
                .iter()
                .find(|(field_name, _)| field_name == name)
                .unwrap_or_else(|| panic!("no palette field named {name}"));
            let (er, eg, eb) = parse_hex(expected);
            let got = actual.1;
            assert!(
                (u8_of(got.r) as i32 - er as i32).abs() <= 1
                    && (u8_of(got.g) as i32 - eg as i32).abs() <= 1
                    && (u8_of(got.b) as i32 - eb as i32).abs() <= 1,
                "token {name}: expected {expected}, got {} (r/g/b {:.4}/{:.4}/{:.4})",
                hex(got),
                got.r,
                got.g,
                got.b,
            );
        }
    }

    #[test]
    fn light_palette_matches_the_css_variables() {
        assert_matches_golden(&ColorPalette::light(), LIGHT_GOLDEN);
    }

    #[test]
    fn dark_palette_matches_the_css_variables() {
        assert_matches_golden(&ColorPalette::dark(), DARK_GOLDEN);
    }

    #[test]
    fn derived_tokens_carry_the_documented_alphas() {
        for (name, palette) in [
            ("light", ColorPalette::light()),
            ("dark", ColorPalette::dark()),
        ] {
            // bg-black/80
            assert_eq!(palette.derived_overlay.a, 0.8, "{name} overlay alpha");
            // shadow-2xl black/25
            assert_eq!(
                palette.derived_dialog_shadow.a, 0.25,
                "{name} dialog shadow alpha"
            );
            // ring-ring/50 keeps the ring hue
            let ring = &palette.ring;
            let focus = &palette.derived_focus_ring;
            assert_eq!(focus.a, 0.5, "{name} focus ring alpha");
            assert!(
                (focus.r - ring.r).abs() < 1e-6
                    && (focus.g - ring.g).abs() < 1e-6
                    && (focus.b - ring.b).abs() < 1e-6,
                "{name} focus ring must keep the --ring hue"
            );
            // toast shadow: primary at 5%
            let primary = &palette.primary;
            let shadow = &palette.derived_toast_shadow;
            assert_eq!(shadow.a, 0.05, "{name} toast shadow alpha");
            assert!(
                (shadow.r - primary.r).abs() < 1e-6 && (shadow.b - primary.b).abs() < 1e-6,
                "{name} toast shadow must keep the --primary hue"
            );
            // Rainbow bar stops: toastify library defaults, identical in
            // both themes (the old UI does not override them).
            assert_eq!(
                hex(&palette.toast_progress_stop_1),
                "#4cd964",
                "{name} stop 1"
            );
            assert_eq!(
                hex(&palette.toast_progress_stop_2),
                "#5ac8fa",
                "{name} stop 2"
            );
            assert_eq!(
                hex(&palette.toast_progress_stop_3),
                "#007aff",
                "{name} stop 3"
            );
            assert_eq!(
                hex(&palette.toast_progress_stop_4),
                "#34aadc",
                "{name} stop 4"
            );
            assert_eq!(
                hex(&palette.toast_progress_stop_5),
                "#5856d6",
                "{name} stop 5"
            );
            assert_eq!(
                hex(&palette.toast_progress_stop_6),
                "#ff2d55",
                "{name} stop 6"
            );
        }
        // destructive ring/menu alphas differ per theme (dark:/ utilities)
        assert_eq!(ColorPalette::light().derived_focus_ring_destructive.a, 0.2);
        assert_eq!(ColorPalette::dark().derived_focus_ring_destructive.a, 0.4);
        assert_eq!(ColorPalette::light().derived_menu_destructive_focus.a, 0.1);
        assert_eq!(ColorPalette::dark().derived_menu_destructive_focus.a, 0.2);
        // Tailwind's default shadow color is plain black at 10%.
        for (name, palette) in [
            ("light", ColorPalette::light()),
            ("dark", ColorPalette::dark()),
        ] {
            assert_eq!(
                palette.derived_default_shadow,
                Rgba {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 0.1
                },
                "{name} default shadow"
            );
            assert_eq!(
                palette.derived_shadow_xs,
                Rgba {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 0.05
                },
                "{name} shadow-xs color"
            );
            // react-toastify defaults the old UI leaves untouched.
            assert_eq!(hex(&palette.toast_info), "#3498db", "{name} toast info");
            assert_eq!(
                hex(&palette.toast_warning),
                "#f1c40f",
                "{name} toast warning"
            );
        }
    }

    #[test]
    fn oklch_achromatic_anchors() {
        // oklch(0.556 0 0) — Tailwind v4 neutral-500 anchor (#737373).
        assert_eq!(hex(&oklch_achromatic(0.556)), "#737373");
        // oklch(0.708 0 0) resolves to #a1a1a1 under the sRGB transfer
        // function (the literal value in globals.css, not v3's #a3a3a3).
        assert_eq!(hex(&oklch_achromatic(0.708)), "#a1a1a1");
        // Black/white anchors: L=0 → 0, L=1 → 1.
        assert_eq!(hex(&oklch_achromatic(0.0)), "#000000");
        assert_eq!(hex(&oklch_achromatic(1.0)), "#ffffff");
    }
}
