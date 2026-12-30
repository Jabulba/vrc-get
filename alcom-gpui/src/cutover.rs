/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! The OS-registration cutover seam (ticket #019).
//!
//! The registration code paths live in [`alcom_core::protocol`] (ticket #004):
//! `install_vcc_protocol` / `uninstall_vcc_protocol`, gated by
//! `should_install_deep_link`. Development builds must register **nothing**
//! with the OS (spec decision #11: the dev identity never conflicts with the
//! shipping app), so registration is activated only at cutover (ticket #024),
//! where the GPUI app *becomes* ALCOM and reuses the original identity.
//!
//! This module is that seam. [`REGISTRATION_POLICY`] is the single switch to
//! flip at cutover; [`startup_registrations`] is the pure decision the guard
//! tests pin down (dev registers nothing, even when the user opted in).

use alcom_core::config::GuiConfig;

/// The registration policy for this build.
///
/// Development builds use [`RegistrationPolicy::Dev`] and register nothing.
/// Ticket #024 (cutover) flips this to [`RegistrationPolicy::Cutover`], which
/// reuses the original app identity and performs OS registration at startup.
pub const REGISTRATION_POLICY: RegistrationPolicy = RegistrationPolicy::Dev;

/// Whether this build activates OS registration (protocols, file
/// associations).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegistrationPolicy {
    /// Development build: register nothing with the OS. The dev identity has
    /// its own bundle ID / window class, so it never conflicts with the
    /// shipping app (spec decision #11).
    Dev,
    /// Cutover build (ticket #024): the GPUI app *is* ALCOM; perform OS
    /// registration at startup, reusing the original identity.
    Cutover,
}

/// A registration action startup should perform.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RegistrationAction {
    /// Install the `vcc://` protocol (and `alcom://` where the platform
    /// registers it too).
    InstallVccProtocol,
}

/// Pure decision: what registration actions should startup perform?
///
/// Mirrors the shipping GUI's startup gate
/// (`should_install_deep_link(app) && config.use_alcom_for_vcc_protocol`), but
/// the [`RegistrationPolicy::Dev`] build short-circuits to nothing no matter
/// what the config or platform says.
pub fn startup_registrations(
    policy: RegistrationPolicy,
    config: &GuiConfig,
    is_appimage: bool,
) -> Vec<RegistrationAction> {
    match policy {
        // Guard: a development build registers nothing with the OS.
        RegistrationPolicy::Dev => Vec::new(),
        RegistrationPolicy::Cutover => {
            if alcom_core::protocol::should_install_deep_link(is_appimage)
                && config.use_alcom_for_vcc_protocol
            {
                vec![RegistrationAction::InstallVccProtocol]
            } else {
                Vec::new()
            }
        }
    }
}

/// Whether the app runs from an AppImage; the AppImage runtime sets
/// `APPIMAGE`. Only the [`RegistrationPolicy::Cutover`] build consults this on
/// Linux — the dev policy registers nothing regardless.
pub fn is_appimage() -> bool {
    std::env::var_os("APPIMAGE").is_some()
}

/// Performs `actions` against the OS. Only ever handed the actions
/// [`startup_registrations`] produced under [`RegistrationPolicy::Cutover`];
/// the dev policy produces none, so this is a no-op for development builds.
///
/// `appimage` is the running AppImage's path, required by the Linux installer;
/// resolving it is cutover (ticket #024) work.
pub async fn execute(actions: &[RegistrationAction], appimage: Option<&std::path::Path>) {
    for action in actions {
        match action {
            RegistrationAction::InstallVccProtocol => {
                alcom_core::protocol::install_vcc_protocol(appimage.map(|p| p.as_os_str())).await;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// THE GUARD: a development build registers nothing with the OS, even when
    /// the user opted in to the VCC protocol and the platform would install it.
    #[test]
    fn dev_policy_registers_nothing() {
        let config = GuiConfig {
            use_alcom_for_vcc_protocol: true, // the user opted in
            ..Default::default()
        };

        // Every platform combination still registers nothing under Dev.
        for is_appimage in [false, true] {
            let actions = startup_registrations(RegistrationPolicy::Dev, &config, is_appimage);
            assert!(
                actions.is_empty(),
                "dev builds must register nothing with the OS (is_appimage={is_appimage})"
            );
        }

        // The build-level switch is Dev, so the wired startup path is inert.
        assert_eq!(REGISTRATION_POLICY, RegistrationPolicy::Dev);
        assert!(startup_registrations(REGISTRATION_POLICY, &config, true).is_empty());
    }

    /// The cutover policy respects the same gate the shipping GUI uses:
    /// `should_install_deep_link && use_alcom_for_vcc_protocol`.
    #[test]
    fn cutover_policy_respects_the_config_gate() {
        let opted_out = GuiConfig {
            use_alcom_for_vcc_protocol: false,
            ..Default::default()
        };
        // Opted out: nothing on any platform.
        for is_appimage in [false, true] {
            assert!(
                startup_registrations(RegistrationPolicy::Cutover, &opted_out, is_appimage)
                    .is_empty()
            );
        }

        let opted_in = GuiConfig {
            use_alcom_for_vcc_protocol: true,
            ..Default::default()
        };
        // Opted in: install exactly when the platform would.
        for is_appimage in [false, true] {
            let actions =
                startup_registrations(RegistrationPolicy::Cutover, &opted_in, is_appimage);
            let platform_installs = alcom_core::protocol::should_install_deep_link(is_appimage);
            assert_eq!(actions.len(), usize::from(platform_installs));
        }
    }
}
