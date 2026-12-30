/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! OS registration policy shared by startup, setup and Settings.
//! Development builds leave the installed application’s URL handlers alone.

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

/// Settings and setup offer registration only when this build can perform it.
pub fn registration_supported(policy: RegistrationPolicy, is_appimage: bool) -> bool {
    policy == RegistrationPolicy::Cutover
        && alcom_core::protocol::should_install_deep_link(is_appimage)
}

pub fn is_appimage() -> bool {
    std::env::var_os("APPIMAGE").is_some()
}

/// Startup and the manual Settings action always pass through the same gate.
pub(crate) async fn register_vcc(enabled: bool) {
    register_with(
        REGISTRATION_POLICY,
        enabled,
        std::env::var_os("APPIMAGE"),
        alcom_core::protocol::install_vcc_protocol,
    )
    .await;
}

async fn register_with(
    policy: RegistrationPolicy,
    enabled: bool,
    appimage: Option<std::ffi::OsString>,
    install: impl AsyncFnOnce(Option<&std::ffi::OsStr>),
) {
    if enabled && registration_supported(policy, appimage.is_some()) {
        install(appimage.as_deref()).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn development_does_not_offer_system_registration() {
        let global = crate::settings_surface::global_info("test");
        assert!(!global.should_install_deep_link);
    }

    #[tokio::test]
    async fn registration_requires_a_supported_build_and_opt_in() {
        assert_eq!(REGISTRATION_POLICY, RegistrationPolicy::Dev);
        for policy in [RegistrationPolicy::Dev, RegistrationPolicy::Cutover] {
            for enabled in [false, true] {
                for appimage in [None, Some(std::ffi::OsString::from("/tmp/ALCOM.AppImage"))] {
                    let mut calls = vec![];
                    register_with(policy, enabled, appimage.clone(), async |path| {
                        calls.push(path.map(std::ffi::OsStr::to_owned));
                    })
                    .await;
                    if policy == RegistrationPolicy::Cutover
                        && enabled
                        && alcom_core::protocol::should_install_deep_link(appimage.is_some())
                    {
                        assert_eq!(calls, vec![appimage]);
                    } else {
                        assert!(
                            calls.is_empty(),
                            "{policy:?} opted in {enabled}, {appimage:?}"
                        );
                    }
                }
            }
        }
    }
}
