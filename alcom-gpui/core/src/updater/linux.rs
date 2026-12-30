/*
 * Copyright (c) 2023 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! Linux install procedure: replace the AppImage in-place, keeping the same
//! filesystem.

use super::unix::*;
use super::{Error, InstallRequest, Result};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

/// ### Expected archive structure:
/// ```text
/// ├── [AppName]_[version]_amd64.AppImage.tar.gz
/// │   └── [AppName]_[version]_amd64.AppImage
/// └── …
/// ```
pub(super) fn install_linux(request: &InstallRequest<'_>) -> Result<()> {
    let bytes = request.bytes;
    let extract_path = request.extract_path;
    let extract_metadata = extract_path.metadata()?;

    // Try multiple candidate temp directories until we find one on the
    // same device as the AppImage (rename requires same filesystem).
    let candidates: Vec<Box<dyn FnOnce() -> Option<PathBuf>>> = vec![
        // normal $TMPDIR (or os specific TMPDIR) typically at `/tmp` but can be tmpfs.
        Box::new(|| Some(std::env::temp_dir())),
        // $XDG_CACHE_HOME likely under $HOME.
        // if vrc-get-gui is installed under home directory, this likely to succeed but
        // if user installed ALCOM to external HDD, not working.
        Box::new(|| {
            std::env::var_os("XDG_CACHE_HOME")
                .map(PathBuf::from)
                .or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".cache")))
        }),
        // As a final fallback, the parent dir of extract path is used.
        // This will leave invisible file in user directory in case of abort so
        // not recommended, but likely to work in most case
        Box::new(|| extract_path.parent().map(|p| p.to_path_buf())),
    ];

    for candidate_fn in candidates {
        let Some(candidate) = candidate_fn() else {
            continue;
        };
        let Ok(tmp_dir) = tempfile::Builder::new()
            .prefix("alcom_update_app")
            .tempdir_in(&candidate)
        else {
            // can be EPERM
            continue;
        };

        let Ok(tmp_metadata) = tmp_dir.path().metadata() else {
            continue;
        };

        // Check that both paths are on the same device.
        let same_device = same_device(&extract_metadata, &tmp_metadata);
        if !same_device {
            continue;
        }

        if !try_install_appimage(bytes, tmp_dir.path(), extract_path)? {
            continue;
        }

        return Ok(());
    }

    Err(Error::TempDirNotOnSameMountPoint)
}

fn try_install_appimage(bytes: &[u8], tmp_dir: &Path, extract_path: &Path) -> Result<bool> {
    //Set permissions on the temp dir.
    set_temp_dir_permissions(tmp_dir).ok(); // not mandatory

    let tmp_app = tmp_dir.join("alcom-installing.AppImage");
    let original_perms = std::fs::metadata(extract_path)?.permissions();

    // Write new AppImage (may be raw bytes or a tar.gz).
    if looks_like_gz(bytes) {
        extract_appimage_from_gz_or_tar_gz(bytes, &tmp_app)?
    } else if looks_like_appimage(bytes) {
        std::fs::write(&tmp_app, bytes)?;
        std::fs::set_permissions(&tmp_app, original_perms)?;
    } else {
        return Err(Error::BinaryNotFoundInArchive);
    }

    match std::fs::rename(tmp_app, extract_path) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::CrossesDevices => Ok(false),
        Err(e) => Err(e.into()),
    }
}

fn extract_appimage_from_gz_or_tar_gz(bytes: &[u8], tmp_app: &Path) -> Result<()> {
    use flate2::read::GzDecoder;
    use std::io::Cursor;

    let mut decoder = GzDecoder::new(Cursor::new(bytes));

    // read 512 bytes for fining header
    let mut header_viewer = [0u8; 512];
    decoder.read_exact(&mut header_viewer[..])?;
    let mut decoder = GzDecoder::new(Cursor::new(bytes));

    if looks_like_tar(header_viewer.as_ref()) {
        let mut archive = tar::Archive::new(decoder);
        for entry in archive.entries()? {
            let mut entry = entry?;
            if let Ok(path) = entry.path()
                && path.extension().and_then(|e| e.to_str()) == Some("AppImage")
            {
                entry.unpack(tmp_app)?;
                return Ok(());
            }
        }
    } else if looks_like_appimage(header_viewer.as_ref()) {
        let mut out = std::fs::File::create(tmp_app)?;
        std::io::copy(&mut decoder, &mut out)?;
        out.flush()?;
        return Ok(());
    }

    Err(Error::BinaryNotFoundInArchive)
}

fn looks_like_gz(bytes: &[u8]) -> bool {
    bytes.len() >= 2 && bytes[0] == 0x1f && bytes[1] == 0x8b
}

fn looks_like_appimage(bytes: &[u8]) -> bool {
    bytes.len() >= 16 && bytes[8] == b'A' && bytes[9] == b'I'
}

fn looks_like_tar(bytes: &[u8]) -> bool {
    bytes.len() >= 512 && (&bytes[257..][..6] == b"ustar\0" || &bytes[257..][..6] == b"ustar ")
}
