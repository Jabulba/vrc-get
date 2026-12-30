/*
 * Copyright (c) 2023 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! Unix helpers shared by the macOS and Linux install procedures.

use super::Result;
use std::io;
use std::path::Path;

// Helper: compare device IDs on Unix to prevent EXDEV
// This is not perfect since same device can be mounted to multiple location but
// I hope precheck can improve update speed.

pub(super) fn same_device(a: &std::fs::Metadata, b: &std::fs::Metadata) -> bool {
    cfg_select! {
        unix => {
            use std::os::unix::fs::MetadataExt as _;
            a.dev() == b.dev()
        }
        _ => {
            let (_, _) = (a, b);
            false
        }
    }
}

pub(super) fn set_temp_dir_permissions(path: &Path) -> Result<()> {
    cfg_select! {
        unix => {
            use std::os::unix::fs::PermissionsExt as _;
            let mut perms = path.metadata()?.permissions();
            perms.set_mode(0o700);
            std::fs::set_permissions(path, perms)?;
        }
        _ => {
            let _ = path;
        }
    }
    Ok(())
}

// returns false for unsupported platforms or filesystem
pub(super) fn swap_fs_entry(file1: &Path, file2: &Path) -> io::Result<bool> {
    cfg_select! {
        target_os = "macos" => {
            use std::ffi::CString;

            let file1 = CString::new(file1.as_os_str().as_encoded_bytes())
                .map_err(|_| io::ErrorKind::InvalidInput)?;
            let file2 = CString::new(file2.as_os_str().as_encoded_bytes())
                .map_err(|_| io::ErrorKind::InvalidInput)?;
            let result = unsafe {
                nix::libc::renamex_np(file1.as_ptr(), file2.as_ptr(), nix::libc::RENAME_SWAP)
            };
            if result == 0 {
                return Ok(true);
            }
            let last_err = io::Error::last_os_error();
            if last_err.raw_os_error() == Some(nix::libc::ENOTSUP) {
                return Ok(false);
            }
            Err(last_err)
        }
        _ => {
            let _ = file1;
            let _ = file2;
            Ok(false)
        }
    }
}
