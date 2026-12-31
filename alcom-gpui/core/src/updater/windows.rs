/*
 * Copyright (c) 2023 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! Windows install procedure: write the installer to a persistent temp file
//! and launch it with `ShellExecuteW` so UAC elevation works correctly.

use super::{CurrentInstallMode, InstallRequest, Result};

/// ### Expected format:
/// A plain `.exe` installer (the ALCOM setup wrapper, which bundles the
/// InnoSetup installer inside it).
pub(super) fn install_windows(request: &InstallRequest<'_>) -> Result<()> {
    // The actual Windows-API code lives in a #[cfg(windows)] block so it
    // only compiles on Windows.  The dispatch to this function already
    // happens on `InstallOs::Windows`, so on every other platform this branch
    // is dead but still compiled.
    let mut tempfile = tempfile::Builder::new()
        .prefix("alcom_updater")
        .suffix(".exe")
        .tempfile()?;
    let installer_path = tempfile.path();
    std::fs::write(installer_path, request.bytes)?;

    fn wide_null(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    let op = wide_null("open");
    let file = wide_null(&installer_path.to_string_lossy());
    let params = build_updater_args(request.args, request.current_install);

    tempfile.disable_cleanup(true);
    drop(tempfile);
    start_installer(op, file, params)?;

    // For windows install, we need to quit app immediately.
    std::process::exit(0);
}

pub(super) fn build_updater_args(
    args: &[String],
    current_install_mode: CurrentInstallMode,
) -> Vec<u16> {
    let mut result = Vec::new();

    for arg in args {
        let arg = if arg.starts_with('!') {
            let Some((name, value)) = arg.split_once(':') else {
                continue; // failed to parse '!' arg
            };

            match name {
                "!peruser" if current_install_mode == CurrentInstallMode::UserInstall => value,
                "!machine" if current_install_mode == CurrentInstallMode::MachineInstall => value,
                _ => continue,
            }
        } else {
            arg.as_str()
        };

        result.push('"' as u16);

        let mut backslash = 0;
        for x in arg.encode_utf16() {
            if x == '"' as u16 {
                for _ in 0..backslash {
                    result.push('\\' as u16);
                }
                result.push('\\' as u16);
            }

            if x == '\\' as u16 {
                backslash += 1;
            } else {
                backslash = 0;
            }
            result.push(x);
        }

        for _ in 0..backslash {
            result.push('\\' as u16);
        }

        result.push('"' as u16);
        result.push(' ' as u16);
    }

    result.push(0); // trailing null

    result
}

// os specific call
fn start_installer(op: Vec<u16>, file: Vec<u16>, params: Vec<u16>) -> Result<()> {
    cfg_select! {
        windows => {
            use ::windows::Win32::UI::Shell::ShellExecuteW;
            use ::windows::Win32::UI::WindowsAndMessaging::SW_SHOW;
            use ::windows::core::PCWSTR;

            unsafe {
                // SAFETY: all pointers remain valid for the duration of the call, since owned vec is passed
                let response = ShellExecuteW(
                    None,
                    PCWSTR(op.as_ptr()),
                    PCWSTR(file.as_ptr()),
                    PCWSTR(params.as_ptr()),
                    PCWSTR(std::ptr::null()),
                    SW_SHOW,
                );

                let response = response.0 as u32;
                if response > 32 {
                    Ok(())
                } else {
                    // Map the error code (<= 32) to an IO Error
                    Err(std::io::Error::from_raw_os_error(response as i32).into())
                }
            }
        }
        _ => {
            let _ = (op, file, params);
            // Unreachable in production (the dispatch only selects the Windows
            // procedure on Windows); an error keeps a hand-built request from
            // panicking the app.
            Err(super::Error::Io(std::io::Error::new(
                std::io::ErrorKind::Unsupported,
                "the installer can only be launched on Windows",
            )))
        }
    }
}
