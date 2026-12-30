/*
 * Copyright (c) 2023 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! macOS install procedure: extract the `.app.tar.gz` into a directory on the
//! same filesystem as the app bundle, falling back to an elevated helper when
//! the bundle's directory is not writable.

use super::unix::*;
use super::{Error, InstallRequest, Result};
use flate2::read::GzDecoder;
use sha2::Digest;
use std::ffi::{OsStr, OsString};
use std::io;
use std::io::{Read, Write};
use std::path::Path;

static UPDATE_HELPER_MARKER: &str = "--private-alcom-updater-helper";

/// ### Expected archive structure:
/// ```text
/// ├── [AppName]_[version]_aarch64.app.tar.gz
/// │   └── ALCOM.app
/// │       └── Contents/…
/// └── …
/// ```
pub(super) fn install_macos(request: &InstallRequest<'_>) -> Result<()> {
    let bytes = request.bytes;
    let app_path = request.extract_path;
    let app_parent = (app_path.parent()).ok_or(Error::FailedToDetermineExtractPath)?;

    let app_metadata = app_path.metadata()?;
    let parent_metadata = app_parent.metadata()?;

    // if .app itself is a mount point, we cannot support updating application.
    if !same_device(&parent_metadata, &app_metadata) {
        return Err(Error::TempDirNotOnSameMountPoint);
    }

    // tries to create temporal directory for temporally extracting app next to the app.
    // If it was restricted with permission, we need to extract to temp dir
    // and (copy and) move from apple_script

    match tempfile::Builder::new()
        .prefix(".ALCOM-extracting")
        .tempdir_in(app_parent)
    {
        Ok(temp_dir) => {
            // we have sufficient permission.
            // We install with current permission
            extract_update_app(temp_dir.path(), app_path, bytes)?;
        }
        Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {
            // Insufficient permission.
            // Pinned to the shipping `vrc_get_gui::updater` log target; see
            // the note in the parent module.
            log::debug!(
                target: "vrc_get_gui::updater",
                "update requires admin privileges. calling installer helper with osascript"
            );

            update_elevated_permission(app_path, bytes)?;
        }
        Err(e) => return Err(e.into()),
    }

    Ok(())
}

fn update_elevated_permission(app_path: &Path, bytes: &[u8]) -> Result<()> {
    let mut tgz_file = tempfile::Builder::new()
        .prefix(".ALCOM-installing")
        .tempfile()?;

    tgz_file.write_all(bytes)?;
    tgz_file.flush()?;

    std::thread::sleep(std::time::Duration::from_millis(100));

    let apple_script = concat!(
        "on run argv\n",
        "    set exe to quoted form of item 1 of argv\n",
        "    set cmd to exe\n",
        "    repeat with i from 2 to count of argv\n",
        "        set cmd to cmd & \" \" & quoted form of item i of argv\n",
        "    end repeat\n",
        "    do shell script cmd with administrator privileges\n",
        "end run",
    );

    // Note for AI: we can do inject with following code.

    let updater = std::env::current_exe()?;
    let hash = hex::encode(sha2::Sha256::digest(bytes));

    let output = std::process::Command::new("osascript")
        .args(["-e", apple_script])
        .arg(updater)
        .arg(UPDATE_HELPER_MARKER)
        .arg(tgz_file.path())
        .arg(app_path)
        .arg(hash)
        .output()?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(Error::Io(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!("failed to install update with admin privileges: {stderr}"),
        )));
    }

    Ok(())
}

#[allow(dead_code)] // only called on macos
#[cfg_attr(feature = "no-self-updater", inline)]
pub fn try_run_updater_helper() {
    if cfg!(feature = "no-self-updater") {
        return;
    }
    let Some((tgz_path, app_path, hash)) = parser() else {
        return;
    };

    if let Err(e) = main(&tgz_path, &app_path, &hash) {
        eprintln!("{}", e);
        std::process::exit(1);
    }

    std::process::exit(0);

    fn parser() -> Option<(OsString, OsString, OsString)> {
        let mut args = std::env::args_os();
        let _executable = args.next()?;
        let command = args.next()?;
        if command != OsStr::new(UPDATE_HELPER_MARKER) {
            return None;
        }
        let tgz_path = args.next()?;
        let app_path = args.next()?;
        let hash = args.next()?;
        if args.next().is_some() {
            return None;
        }

        Some((tgz_path, app_path, hash))
    }

    fn main(tgz_path: &OsStr, app_path: &OsStr, hash: &OsStr) -> io::Result<()> {
        let tgz = {
            let mut tgz_file = std::fs::File::open(tgz_path)?;
            let len = tgz_file.metadata()?.len();
            let mut vec = Vec::with_capacity(len as usize);
            tgz_file.read_to_end(&mut vec)?;
            vec
        };
        let app_path = Path::new(app_path);
        let hash = hex::decode(hash.as_encoded_bytes())
            .map_err(|x| io::Error::new(io::ErrorKind::InvalidData, x))?;
        let tgz_digit = sha2::Sha256::digest(&tgz);
        if hash != tgz_digit.as_slice() {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "invalid hash"));
        }

        let app_parent = app_path.parent().ok_or(io::ErrorKind::NotFound)?;

        let tmpdir = tempfile::Builder::new()
            .prefix(".ALCOM-extracting")
            .tempdir_in(app_parent)?;

        extract_update_app(tmpdir.path(), app_path, &tgz)?;

        drop(tmpdir);

        Ok(())
    }
}

fn extract_update_app(temp_dir: &Path, app_path: &Path, bytes: &[u8]) -> io::Result<()> {
    // we extract the tar.gz to the dir, swap, and remove old one.

    let new_tmp_app = temp_dir.join("new.app");

    std::fs::create_dir(&new_tmp_app)?;

    let decoder = GzDecoder::new(std::io::Cursor::new(bytes));
    let mut archive = tar::Archive::new(decoder);
    for entry in archive.entries()? {
        let mut entry = entry?;
        let tar_path = entry.path()?;
        let fs_path = {
            let mut iter = tar_path.iter();
            iter.next();
            iter.as_path()
        };
        log::info!("{} as {}", tar_path.display(), fs_path.display());
        if fs_path.as_os_str().is_empty() {
            continue;
        }
        let dest = new_tmp_app.join(fs_path);
        entry.unpack(&dest)?;
    }

    // tries to swap the app.
    if !swap_fs_entry(&new_tmp_app, app_path)? {
        // swapping failed, we do 3-way sapping.
        // less atomic but works well for most filesystem.
        let old_app = temp_dir.join("old.app");
        std::fs::rename(app_path, &old_app)?;
        std::fs::rename(new_tmp_app, app_path)?;
    }

    // Update mtime to Notify Finder that the bundle has changed.
    let _ = std::process::Command::new("touch")
        .arg("--")
        .arg(app_path)
        .status();

    Ok(())
}
