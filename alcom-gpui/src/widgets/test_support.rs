/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! Headless test harness for the widget kit — the kit's own parity surface.
//!
//! Two tiers, mirroring the project's testing strategy:
//! - **Render tier** (Linux): [`capture_widget`] renders a widget tree with
//!   the real text system and GPU renderer through `HeadlessAppContext` and
//!   captures the frame (the pattern proven by #008 and documented in
//!   alcom-gpui-notes/03-gpui-exploration.md §3.6 — native screenshot
//!   capture hangs on the dev hosts, so headless capture is the evidence).
//!   Pixel assertions prove the widget painted the token colors at the
//!   token geometry in each theme.
//! - **Interaction tier** (all platforms): tests drive widgets through
//!   gpui's `TestAppContext` (`simulate_click`, `simulate_keystrokes`,
//!   `dispatch_keystroke`) and assert on widget state — no pixels needed.

use gpui::AppContext;
#[cfg(target_os = "linux")]
use gpui::{App, Entity, Render, Rgba, Window};

/// Opens a headless window rendering `build`, settles it, and captures the
/// frame at a pinned 1× scale factor.
///
/// `TestWindow` defaults to scale factor 2.0 (03 note §2.7); pinning to 1.0
/// keeps pixel coordinates equal to logical coordinates so tests can reason
/// in CSS pixels like the old UI does.
#[cfg(target_os = "linux")]
pub fn capture_widget<V>(
    build: impl FnOnce(&mut Window, &mut App) -> Entity<V>,
    size: gpui::Size<gpui::Pixels>,
) -> image::RgbaImage
where
    V: Render + 'static,
{
    use gpui::{AnyWindowHandle, HeadlessAppContext};
    use std::sync::Arc;

    let text_system = Arc::new(gpui_renderer_wgpu::CosmicTextSystem::new("Noto Sans"));
    let mut cx = HeadlessAppContext::with_platform(text_system, Arc::new(()), || {
        gpui_platform::current_headless_renderer()
    });

    let window = cx.open_window(size, build).unwrap();
    let handle: AnyWindowHandle = window.into();
    cx.simulate_window_scale_factor_change(handle, 1.0);
    cx.run_until_parked();
    // The headless window starts with the pointer at (0,0): any widget
    // covering the origin would be captured in its hover state. Move the
    // pointer outside the window and redraw within the same pass: hover
    // refinements are evaluated at draw time from the mouse position, but
    // a mouse move only defers the hover bookkeeping — it never marks the
    // window dirty, so parking alone would not repaint.
    cx.update_window(handle, |_, window, cx| {
        window.simulate_mouse_move(gpui::point(gpui::px(-1000.0), gpui::px(-1000.0)), cx);
        window.draw(cx).clear(cx);
    })
    .unwrap();

    cx.capture_screenshot(handle).unwrap()
}

/// The RGB channels of one pixel, opaque.
#[cfg(target_os = "linux")]
pub fn pixel_rgb(img: &image::RgbaImage, x: u32, y: u32) -> [u8; 3] {
    let pixel = img.get_pixel(x, y);
    [pixel.0[0], pixel.0[1], pixel.0[2]]
}

/// Parses `#rrggbb` into RGB channels.
#[cfg(target_os = "linux")]
pub fn parse_hex(hex: &str) -> [u8; 3] {
    let hex = hex.strip_prefix('#').unwrap_or(hex);
    [
        u8::from_str_radix(&hex[0..2], 16).unwrap(),
        u8::from_str_radix(&hex[2..4], 16).unwrap(),
        u8::from_str_radix(&hex[4..6], 16).unwrap(),
    ]
}

/// Formats an [`Rgba`] as `#rrggbb` (the mirror of [`parse_hex`]).
#[cfg(target_os = "linux")]
pub fn to_hex(color: Rgba) -> String {
    format!(
        "#{:02x}{:02x}{:02x}",
        (color.r * 255.0).round() as u8,
        (color.g * 255.0).round() as u8,
        (color.b * 255.0).round() as u8
    )
}

/// Asserts a pixel matches the expected RGB within `tolerance` per channel.
///
/// The tolerance covers text antialiasing and GPU blending at edges; solid
/// token areas assert exact equality (tolerance 0).
#[cfg(target_os = "linux")]
pub fn assert_pixel_near(
    img: &image::RgbaImage,
    x: u32,
    y: u32,
    expected: [u8; 3],
    tolerance: u8,
    context: &str,
) {
    let actual = pixel_rgb(img, x, y);
    for channel in 0..3 {
        let diff = actual[channel].abs_diff(expected[channel]);
        assert!(
            diff <= tolerance,
            "{context}: pixel ({x},{y}) channel {channel}: expected {}±{tolerance}, got {} (full {expected:?} vs {actual:?})",
            expected[channel],
            actual[channel],
        );
    }
}

/// Counts pixels matching `expected` within `tolerance` per channel — the
/// "did the widget paint this token color at all" gate.
#[cfg(target_os = "linux")]
pub fn count_pixels_near(img: &image::RgbaImage, expected: [u8; 3], tolerance: u8) -> usize {
    let mut count = 0;
    for y in 0..img.height() {
        for x in 0..img.width() {
            let pixel = pixel_rgb(img, x, y);
            if (0..3).all(|channel| pixel[channel].abs_diff(expected[channel]) <= tolerance) {
                count += 1;
            }
        }
    }
    count
}

/// A window point in logical (CSS) pixels.
pub fn point(x: f32, y: f32) -> gpui::Point<gpui::Pixels> {
    gpui::point(gpui::px(x), gpui::px(y))
}

/// Source-over compositing: `top` at its own alpha over opaque `base`.
///
/// gpui paints drop shadows behind an element's full bounds, so a
/// transparent or semi-transparent fill composites over the *shaded* page
/// rather than the bare page. (The old UI ran in a browser, which clips an
/// outer shadow at the border box — see the shadow note in theme-tokens.md.)
#[cfg(target_os = "linux")]
pub fn over(base: Rgba, top: Rgba) -> Rgba {
    Rgba {
        r: top.r * top.a + base.r * (1.0 - top.a),
        g: top.g * top.a + base.g * (1.0 - top.a),
        b: top.b * top.a + base.b * (1.0 - top.a),
        a: 1.0,
    }
}

/// Dispatches a full key press: KeyDown followed by KeyUp.
///
/// gpui's `simulate_keystrokes` only sends KeyDown, but the built-in
/// enter/space activation of interactive elements fires on KeyUp — the
/// KeyDown records the focus generation and the KeyUp matches it to
/// synthesize the keyboard `ClickEvent`. Any test where "the user pressed
/// the key" must activate the widget has to dispatch both halves.
pub fn simulate_key_press(
    window: gpui::AnyWindowHandle,
    keystroke: &'static str,
    cx: &mut gpui::VisualTestContext,
) {
    let keystroke = gpui::Keystroke::parse(keystroke).unwrap();
    cx.update_window(window, |_, window, cx| {
        window.dispatch_keystroke(keystroke.clone(), cx);
        window.dispatch_event(
            gpui::PlatformInput::KeyUp(gpui::KeyUpEvent { keystroke }),
            cx,
        );
    })
    .unwrap();
    cx.run_until_parked();
}

/// Redraws the window synchronously, the way gpui's own window tests do.
///
/// gpui repaints automatically only when entity observers notify a change;
/// state moves that bypass entities — window focus, for one — leave the
/// previous frame's element tree and listeners in place. Interactive
/// elements register their keyboard listeners only while focused at paint
/// time, so a test that focuses a widget must repaint before dispatching
/// keys for those listeners to exist.
pub fn redraw_window(window: gpui::AnyWindowHandle, cx: &mut gpui::VisualTestContext) {
    cx.update_window(window, |_, window, cx| {
        window.draw(cx).clear(cx);
    })
    .unwrap();
}
