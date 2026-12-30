/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! The theme system: typed design tokens mirroring the old UI's shadcn/zinc
//! CSS variables, in light and dark — each also in the compact-density
//! variant the old UI's `data-compact` attribute selects — with
//! system-appearance tracking.
//!
//! The old UI (`vrc-get-gui`) picks its theme the same way on every platform:
//! a `theme` setting of `"system" | "light" | "dark"` is written as a class
//! on `<html>` (`lib/global-info.ts`), and `globals.css` resolves the CSS
//! variables — `.dark` forces dark, `.system` follows
//! `prefers-color-scheme: dark`. [`ThemeMode`] mirrors those three values;
//! [`ThemeState`] resolves the effective palette from the mode plus the
//! window's OS appearance (`Window::appearance`, tracked through
//! [`observe_appearance`]) — the native counterpart of the old UI's media
//! query.
//!
//! Widgets compose exclusively from [`Theme`]; see [`palette`] for colors,
//! [`metrics`] for spacing/radii/typography/shadows/effects, and
//! `alcom-gpui/docs/theme-tokens.md` for the full token ↔ CSS variable
//! mapping.

pub mod metrics;
pub mod palette;

use gpui::{App, Subscription, Window, WindowAppearance};
use metrics::{Effects, Radii, Shadows, Spacing, Typography};
use palette::ColorPalette;
use std::sync::LazyLock;

/// The user-facing theme choice, mirroring the old UI's `theme` setting
/// (`"system" | "light" | "dark"`, default `"system"` — `alcom-core` config).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ThemeMode {
    /// Follow the OS appearance (`.system` + `prefers-color-scheme`).
    #[default]
    System,
    /// Always light (`.light` class; `:root` variables).
    Light,
    /// Always dark (`.dark` class).
    Dark,
}

impl ThemeMode {
    /// Parses the setting value the old UI stores (`"system"`/`"light"`/
    /// `"dark"`). Unknown values fall back to [`ThemeMode::System`], the
    /// setting's default.
    pub fn parse(value: &str) -> Self {
        match value {
            "light" => Self::Light,
            "dark" => Self::Dark,
            _ => Self::System,
        }
    }

    /// The setting value this mode round-trips to.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }
}

/// The resolved design tokens every widget renders from: the semantic color
/// palette plus the theme-independent metric scales.
///
/// [`Copy`]: the whole theme is plain data (~700 bytes), so views hold one
/// and hand out references; the statics below own the canonical instances.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    /// Semantic colors (light or dark palette).
    pub colors: ColorPalette,
    /// Whether these are the dark tokens (the old UI's `.dark` variables).
    /// Widgets use it only for mode-dependent effects such as the ghost
    /// button's `dark:hover:bg-accent/50` alpha.
    pub is_dark: bool,
    /// Whether this is the compact-density variant: the old UI's root
    /// `data-compact="true"` attribute ("Compact GUI Elements" setting)
    /// shrinks controls and gaps through its `compact:` variant classes.
    /// Colors and metric scales are shared with the non-compact theme.
    pub compact: bool,
    /// Spacing scale.
    pub spacing: Spacing,
    /// Corner radii.
    pub radii: Radii,
    /// Typography sizes.
    pub typography: Typography,
    /// Shadow geometry.
    pub shadows: Shadows,
    /// Effect constants (alphas, disabled opacity).
    pub effects: Effects,
}

static LIGHT: LazyLock<Theme> =
    LazyLock::new(|| Theme::with_colors(ColorPalette::light(), false, false));
static DARK: LazyLock<Theme> =
    LazyLock::new(|| Theme::with_colors(ColorPalette::dark(), true, false));
static LIGHT_COMPACT: LazyLock<Theme> =
    LazyLock::new(|| Theme::with_colors(ColorPalette::light(), false, true));
static DARK_COMPACT: LazyLock<Theme> =
    LazyLock::new(|| Theme::with_colors(ColorPalette::dark(), true, true));

impl Theme {
    fn with_colors(colors: ColorPalette, is_dark: bool, compact: bool) -> Self {
        Self {
            colors,
            is_dark,
            compact,
            spacing: Spacing::new(),
            radii: Radii::new(),
            typography: Typography::new(),
            shadows: Shadows::new(),
            effects: Effects::new(),
        }
    }

    /// The light-theme tokens (`globals.css` `:root`).
    pub fn light() -> &'static Self {
        &LIGHT
    }

    /// The dark-theme tokens (`globals.css` `.dark`).
    pub fn dark() -> &'static Self {
        &DARK
    }

    /// The light-theme tokens in compact density (the old UI's
    /// `data-compact` attribute over `:root`).
    pub fn light_compact() -> &'static Self {
        &LIGHT_COMPACT
    }

    /// The dark-theme tokens in compact density.
    pub fn dark_compact() -> &'static Self {
        &DARK_COMPACT
    }

    /// Resolves the effective theme: [`ThemeMode::System`] follows the window
    /// appearance (the gpui equivalent of the old UI's
    /// `prefers-color-scheme` media query; vibrant variants map like gpui's
    /// own `Colors::for_appearance` does), the explicit modes do not.
    pub fn for_mode(mode: ThemeMode, appearance: WindowAppearance) -> &'static Self {
        Self::for_mode_compact(mode, appearance, false)
    }

    /// [`Self::for_mode`] plus the compact-density flag: the old UI's
    /// `data-compact="true"` root attribute (set by the "Compact GUI
    /// Elements" setting) selects the compact density variants of the
    /// same palette.
    pub fn for_mode_compact(
        mode: ThemeMode,
        appearance: WindowAppearance,
        compact: bool,
    ) -> &'static Self {
        let dark = match mode {
            ThemeMode::Light => false,
            ThemeMode::Dark => true,
            ThemeMode::System => {
                matches!(
                    appearance,
                    WindowAppearance::Dark | WindowAppearance::VibrantDark
                )
            }
        };
        match (dark, compact) {
            (false, false) => Self::light(),
            (true, false) => Self::dark(),
            (false, true) => Self::light_compact(),
            (true, true) => Self::dark_compact(),
        }
    }
}

/// The view-side theme state: the chosen [`ThemeMode`] plus the observed OS
/// appearance, resolving to the effective [`Theme`].
///
/// Views hold this, register [`observe_appearance`] once, and re-render when
/// [`ThemeState::set_appearance`] reports a change — the native equivalent of
/// the old UI swapping the `<html>` class and letting CSS cascade.
#[derive(Clone, Debug)]
pub struct ThemeState {
    mode: ThemeMode,
    appearance: WindowAppearance,
    compact: bool,
}

impl ThemeState {
    pub fn new(mode: ThemeMode, appearance: WindowAppearance, compact: bool) -> Self {
        Self {
            mode,
            appearance,
            compact,
        }
    }

    /// The effective tokens for the current mode + appearance + compact.
    pub fn theme(&self) -> &'static Theme {
        Theme::for_mode_compact(self.mode, self.appearance, self.compact)
    }

    pub fn mode(&self) -> ThemeMode {
        self.mode
    }

    pub fn appearance(&self) -> WindowAppearance {
        self.appearance
    }

    /// Whether the "Compact GUI Elements" setting is on.
    pub fn compact(&self) -> bool {
        self.compact
    }

    /// Applies a user theme choice; returns whether the effective theme
    /// changed (callers notify the view only then).
    pub fn set_mode(&mut self, mode: ThemeMode) -> bool {
        let before = *self.theme();
        self.mode = mode;
        *self.theme() != before
    }

    /// Applies an observed OS appearance change; returns whether the
    /// effective theme changed.
    pub fn set_appearance(&mut self, appearance: WindowAppearance) -> bool {
        let before = *self.theme();
        self.appearance = appearance;
        *self.theme() != before
    }

    /// Applies the "Compact GUI Elements" setting; returns whether the
    /// effective theme changed. The old UI sets the root `data-compact`
    /// attribute when the setting write succeeds (settings
    /// `common-setting-parts.tsx:222-227`); this is the effective-change
    /// notification counterpart.
    pub fn set_compact(&mut self, compact: bool) -> bool {
        let before = *self.theme();
        self.compact = compact;
        *self.theme() != before
    }
}

/// Registers OS-appearance observation for a window: every appearance change
/// runs `on_change` with the window's new appearance. This is the gpui
/// counterpart of the old UI's `prefers-color-scheme` tracking under the
/// `.system` class; the returned subscription keeps the observation alive.
pub fn observe_appearance(
    window: &mut Window,
    on_change: impl Fn(WindowAppearance, &mut App) + 'static,
) -> Subscription {
    window.observe_window_appearance(move |window, cx| on_change(window.appearance(), cx))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_mode_round_trips_the_setting_values() {
        assert_eq!(ThemeMode::parse("system"), ThemeMode::System);
        assert_eq!(ThemeMode::parse("light"), ThemeMode::Light);
        assert_eq!(ThemeMode::parse("dark"), ThemeMode::Dark);
        // Unknown values fall back to the setting's default.
        assert_eq!(ThemeMode::parse("nonsense"), ThemeMode::System);
        assert_eq!(ThemeMode::default(), ThemeMode::System);
        assert_eq!(ThemeMode::System.as_str(), "system");
        assert_eq!(ThemeMode::Light.as_str(), "light");
        assert_eq!(ThemeMode::Dark.as_str(), "dark");
    }

    #[test]
    fn explicit_modes_ignore_the_appearance() {
        for appearance in [
            WindowAppearance::Light,
            WindowAppearance::Dark,
            WindowAppearance::VibrantLight,
            WindowAppearance::VibrantDark,
        ] {
            assert_eq!(
                *Theme::for_mode(ThemeMode::Light, appearance),
                *Theme::light()
            );
            assert_eq!(
                *Theme::for_mode(ThemeMode::Dark, appearance),
                *Theme::dark()
            );
        }
    }

    #[test]
    fn system_mode_follows_the_appearance() {
        // gpui's own Colors::for_appearance mapping: vibrant variants map
        // like their base appearance.
        assert_eq!(
            *Theme::for_mode(ThemeMode::System, WindowAppearance::Light),
            *Theme::light()
        );
        assert_eq!(
            *Theme::for_mode(ThemeMode::System, WindowAppearance::VibrantLight),
            *Theme::light()
        );
        assert_eq!(
            *Theme::for_mode(ThemeMode::System, WindowAppearance::Dark),
            *Theme::dark()
        );
        assert_eq!(
            *Theme::for_mode(ThemeMode::System, WindowAppearance::VibrantDark),
            *Theme::dark()
        );
    }

    #[test]
    fn theme_state_notifies_only_on_effective_changes() {
        let mut state = ThemeState::new(ThemeMode::System, WindowAppearance::Light, false);
        assert_eq!(*state.theme(), *Theme::light());

        // Light mode under a dark OS: still light, and switching to it from
        // system-light changes nothing effective.
        assert!(!state.set_mode(ThemeMode::Light));
        // Dark OS appearance under light mode: no effective change.
        assert!(!state.set_appearance(WindowAppearance::Dark));
        assert_eq!(*state.theme(), *Theme::light());
        // Back to system under dark: effective change to dark.
        assert!(state.set_mode(ThemeMode::System));
        assert_eq!(*state.theme(), *Theme::dark());
        // Same appearance again: no change.
        assert!(!state.set_appearance(WindowAppearance::VibrantDark));
        // Vibrant light under system: back to light.
        assert!(state.set_appearance(WindowAppearance::VibrantLight));
        assert_eq!(*state.theme(), *Theme::light());
    }

    #[test]
    fn light_and_dark_themes_differ_only_in_colors() {
        let light = Theme::light();
        let dark = Theme::dark();
        assert_ne!(light, dark);
        assert_ne!(light.colors, dark.colors);
        // Metric scales are theme-independent by construction.
        assert_eq!(light.spacing, dark.spacing);
        assert_eq!(light.radii, dark.radii);
        assert_eq!(light.typography, dark.typography);
        assert_eq!(light.shadows, dark.shadows);
        assert_eq!(light.effects, dark.effects);
    }

    #[test]
    fn compact_resolution_and_change_notification() {
        let mut state = ThemeState::new(ThemeMode::System, WindowAppearance::Light, false);
        assert_eq!(*state.theme(), *Theme::light());
        // Toggling compact changes the effective theme (the density
        // variant), like the old UI's root `data-compact` attribute.
        assert!(state.set_compact(true));
        assert!(state.compact());
        assert_eq!(*state.theme(), *Theme::light_compact());
        // Same value again: no effective change.
        assert!(!state.set_compact(true));
        // Dark mode under compact: the dark compact variant.
        assert!(state.set_mode(ThemeMode::Dark));
        assert_eq!(*state.theme(), *Theme::dark_compact());
        // Explicit light ignores the appearance; compact still applies.
        assert!(state.set_mode(ThemeMode::Light));
        assert_eq!(*state.theme(), *Theme::light_compact());
        // Back to non-compact.
        assert!(state.set_compact(false));
        assert_eq!(*state.theme(), *Theme::light());
    }

    #[test]
    fn compact_variants_share_metrics_with_their_base_theme() {
        // Compact changes density only where widgets opt in; colors and
        // metric scales are shared (the old UI's `compact:` classes never
        // restyle wholesale).
        for (base, compact) in [
            (Theme::light(), Theme::light_compact()),
            (Theme::dark(), Theme::dark_compact()),
        ] {
            assert_ne!(base, compact);
            assert!(!base.compact);
            assert!(compact.compact);
            assert_eq!(base.colors, compact.colors);
            assert_eq!(base.spacing, compact.spacing);
            assert_eq!(base.radii, compact.radii);
            assert_eq!(base.typography, compact.typography);
        }
        assert_ne!(Theme::light_compact(), Theme::dark_compact());
        // for_mode_compact resolves all four combinations.
        assert_eq!(
            *Theme::for_mode_compact(ThemeMode::Light, WindowAppearance::Dark, true),
            *Theme::light_compact()
        );
        assert_eq!(
            *Theme::for_mode_compact(ThemeMode::Dark, WindowAppearance::Light, true),
            *Theme::dark_compact()
        );
        assert_eq!(
            *Theme::for_mode_compact(ThemeMode::System, WindowAppearance::VibrantDark, true),
            *Theme::dark_compact()
        );
        assert_eq!(
            *Theme::for_mode_compact(ThemeMode::System, WindowAppearance::VibrantLight, false),
            *Theme::light()
        );
    }
}
