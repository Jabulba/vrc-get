/*
 * Copyright (c) 2023 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! `vcc://` protocol registration and the related install decisions.
//!
//! The functions take plain values (e.g. the AppImage path on Linux) instead of
//! UI-framework handles so that both UIs can call them. Errors are logged, not
//! returned, to keep the behavior of the original Tauri commands.

use std::ffi::OsStr;

/// Whether ALCOM should offer installing the `vcc://` deep-link protocol.
///
/// `is_appimage` tells whether the app runs from an AppImage on Linux, the only
/// environment where the registration is offered there.
#[allow(unused_variables)]
pub fn should_install_deep_link(is_appimage: bool) -> bool {
    cfg_select! {
        target_os = "macos" => false,
        target_os = "windows" => true,
        target_os = "linux" => is_appimage,
    }
}

/// Whether [`install_vcc_protocol`] registers the `alcom:` scheme together with the `vcc:` scheme.
#[allow(unused_variables)]
pub fn registers_alcom_scheme(is_appimage: bool) -> bool {
    cfg_select! {
        target_os = "macos" => false,
        target_os = "windows" => false,
        target_os = "linux" => is_appimage,
    }
}

/// App ID of the desktop entry file registering the deep-link schemes on Linux.
#[cfg(target_os = "linux")]
const LINUX_DESKTOP_APP_ID: &str = "com.anatawa12.vrc_get";

/// Installs the `vcc://` protocol registration for the current user.
///
/// On Linux, `appimage` must be the path of the running AppImage; the desktop
/// entry's `Exec` points to it. It is ignored on the other platforms.
pub async fn install_vcc_protocol(appimage: Option<&OsStr>) {
    cfg_select! {
        target_os = "macos" => {
            let _ = appimage;
            log::error!("deep_link_install_vcc is not supported on macos");
        }
        target_os = "windows" => {
            let _ = appimage;
            // for windows, install to registry
            fn impl_() -> std::io::Result<()> {
                let exe = std::env::current_exe()?;
                let exe = exe.to_string_lossy();

                let (key, _) = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
                    .create_subkey("Software\\Classes\\vcc")?;
                key.set_value("URL Protocol", &"")?;
                let (default_icon, _) = key.create_subkey("DefaultIcon")?;
                default_icon.set_value("", &format!("\"{exe}\",0"))?;
                let (command, _) = key.create_subkey("shell\\open\\command")?;
                command.set_value("", &format!("\"{exe}\" link \"%1\""))?;
                Ok(())
            }

            if let Err(e) = impl_() {
                log::error!("Failed to install vcc deep link: {e}");
            }
        }
        target_os = "linux" => {
            // for linux, create a desktop entry
            // https://specifications.freedesktop.org/desktop-entry-spec/desktop-entry-spec-latest.html

            let Some(home_dir) = dirs_next::data_dir() else {
                log::error!("Failed to get XDG_DATA_HOME");
                return;
            };
            let applications_dir = home_dir.join("applications");
            let desktop_file = desktop_file_path(&home_dir);

            let Some(appimage_path) = appimage.and_then(|x| x.to_str()) else {
                log::error!("Failed to get appimage path");
                return;
            };

            let contents = desktop_entry_contents(appimage_path);

            if let Err(e) = tokio::fs::create_dir_all(&applications_dir).await {
                log::error!("Failed to create applications directory: {e}");
                return;
            }

            if let Err(e) = tokio::fs::write(&desktop_file, &contents).await {
                log::error!("Failed to write desktop file: {e}");
                return;
            }

            log::info!("Desktop file created: {}", desktop_file.display());

            if let Err(e) = tokio::process::Command::new("update-desktop-database")
                .arg(&applications_dir)
                .status()
                .await
            {
                log::error!("Failed to call update-desktop-database: {e}");
            }
        }
    }
}

/// Uninstalls the `vcc://` protocol registration for the current user.
pub async fn uninstall_vcc_protocol() {
    cfg_select! {
        target_os = "macos" => {
            log::error!("deep_link_uninstall_vcc is not supported on macos");
        }
        target_os = "windows" => {
            // for windows, remove the registry keys
            fn impl_() -> std::io::Result<()> {
                winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
                    .delete_subkey_all("Software\\Classes\\vcc")?;
                Ok(())
            }

            if let Err(e) = impl_() {
                // the message says "install" like the original Tauri command; kept for
                // identical behavior
                log::error!("Failed to install vcc deep link: {e}");
            }
        }
        target_os = "linux" => {
            // for linux, remove the desktop entry
            // https://specifications.freedesktop.org/desktop-entry-spec/desktop-entry-spec-latest.html

            let Some(home_dir) = dirs_next::data_dir() else {
                log::error!("Failed to get XDG_DATA_HOME");
                return;
            };
            let desktop_file = desktop_file_path(&home_dir);

            match tokio::fs::remove_file(&desktop_file).await {
                Ok(()) => {
                    log::info!("Desktop file removed: {}", desktop_file.display());
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    log::info!("Desktop file was not found: {}", desktop_file.display());
                    return;
                }
                Err(e) => {
                    log::error!("Failed to remove desktop file: {e}");
                    return;
                }
            }

            if let Err(e) = tokio::process::Command::new("update-desktop-database")
                .arg(home_dir.join("applications"))
                .status()
                .await
            {
                log::error!("Failed to call update-desktop-database: {e}");
            }
        }
    }
}

/// Path of the desktop entry file registering the deep-link schemes.
#[cfg(target_os = "linux")]
fn desktop_file_path(data_dir: &std::path::Path) -> std::path::PathBuf {
    data_dir
        .join("applications")
        .join(format!("{LINUX_DESKTOP_APP_ID}.desktop"))
}

/// Contents of the desktop entry file registering the deep-link schemes.
#[cfg(target_os = "linux")]
fn desktop_entry_contents(appimage_path: &str) -> String {
    format!(
        r#"[Desktop Entry]
Type=Application
Name=ALCOM
Exec="{appimage_path}" link %u
NoDisplay=true
Terminal=false
MimeType=x-scheme-handler/vcc;x-scheme-handler/alcom;
Categories=Utility;
"#,
        appimage_path = escape(appimage_path)
    )
}

/// Escapes `s` for embedding in a desktop entry `Exec` value.
#[cfg(target_os = "linux")]
fn escape(s: &str) -> String {
    s.replace('\\', r#"\\\\"#)
        .replace('`', r#"\\`"#)
        .replace('$', r#"\\$"#)
        .replace('"', r#"\\""#)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "linux")]
    #[test]
    fn should_install_deep_link_depends_on_appimage_on_linux() {
        assert!(should_install_deep_link(true));
        assert!(!should_install_deep_link(false));
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn should_install_deep_link_on_windows() {
        assert!(should_install_deep_link(false));
        assert!(should_install_deep_link(true));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn should_not_install_deep_link_on_macos() {
        assert!(!should_install_deep_link(true));
        assert!(!should_install_deep_link(false));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn alcom_scheme_registration_depends_on_appimage_on_linux() {
        assert!(registers_alcom_scheme(true));
        assert!(!registers_alcom_scheme(false));
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn alcom_scheme_is_never_registered_on_windows() {
        assert!(!registers_alcom_scheme(true));
        assert!(!registers_alcom_scheme(false));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn alcom_scheme_is_never_registered_on_macos() {
        assert!(!registers_alcom_scheme(true));
        assert!(!registers_alcom_scheme(false));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn escapes_special_characters_for_desktop_entries() {
        // pins the legacy escaping behavior of the Tauri app
        assert_eq!(escape(r#"a\b`c$d"e"#), r#"a\\\\b\\`c\\$d\\"e"#);
        assert_eq!(escape("/tmp/AppRun"), "/tmp/AppRun");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn desktop_entry_registers_both_schemes() {
        let contents = desktop_entry_contents("/tmp/AppRun");
        assert!(contents.contains("Exec=\"/tmp/AppRun\" link %u"));
        assert!(contents.contains("MimeType=x-scheme-handler/vcc;x-scheme-handler/alcom;"));
        assert!(contents.contains("Name=ALCOM"));
        assert!(contents.contains("NoDisplay=true"));
        assert!(contents.starts_with("[Desktop Entry]\n"));
    }
}
