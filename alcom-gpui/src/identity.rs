/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! Development identity of the GPUI app.
//!
//! Spec decision #11 (001-alcom-gpui-parity-spec.md): development builds use
//! a distinct dev bundle ID and window class and perform **no** OS
//! registrations (no protocols, no file associations), so they never conflict
//! with the shipping Tauri app. The cutover release reuses the original
//! identifiers and performs registration at swap time (ticket #022/#024).

/// Reverse-DNS development identity, used as the GPUI window `app_id`
/// (X11 WM_CLASS / Wayland app id) and the platform app identity.
///
/// Deliberately distinct from the shipping app's identifier
/// `com.anatawa12.vrc-get-gui` (vrc-get-gui/Tauri.toml); see the tests below.
pub const DEV_APP_ID: &str = "com.anatawa12.alcom-gpui.dev";

/// Human-readable name of the dev build; doubles as the window title so a
/// human comparing the two apps side by side can tell them apart.
pub const DEV_APP_NAME: &str = "ALCOM (GPUI dev)";

/// The HTTP user agent the dev build sends, identifying it as a development
/// build of ALCOM. Distinct from the shipping GUI's `vrc-get-gui/...` agent so
/// server-side logs can tell the two apart (spec decision #11).
pub fn dev_user_agent() -> String {
    concat!(
        "alcom-gpui-dev/",
        env!("CARGO_PKG_VERSION"),
        " (A development build of ALCOM, A.K.K.) (",
        env!("CARGO_PKG_HOMEPAGE"),
        ")",
    )
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The shipping app's identifier (vrc-get-gui/Tauri.toml `identifier`).
    /// Guard constant: if the dev identity ever collides with it, the test
    /// below must fail — the two apps must stay separable at the OS level.
    const SHIPPING_APP_ID: &str = "com.anatawa12.vrc-get-gui";

    #[test]
    fn dev_identity_is_distinct_from_the_shipping_app() {
        assert_ne!(DEV_APP_ID, SHIPPING_APP_ID);
        assert!(
            !DEV_APP_ID.contains(SHIPPING_APP_ID),
            "dev identity must not embed the shipping identity"
        );
        assert!(
            DEV_APP_ID.ends_with(".dev"),
            "dev identity must be marked as a development build"
        );
    }

    #[test]
    fn dev_app_name_marks_the_dev_build() {
        assert!(DEV_APP_NAME.to_lowercase().contains("dev"));
        assert!(!DEV_APP_NAME.is_empty());
    }

    #[test]
    fn dev_user_agent_marks_the_dev_build() {
        let agent = dev_user_agent();
        assert!(
            agent.to_lowercase().contains("dev"),
            "user agent must mark the dev build: {agent}"
        );
        assert!(
            !agent.starts_with("vrc-get-gui"),
            "user agent must not impersonate the shipping GUI: {agent}"
        );
    }
}
