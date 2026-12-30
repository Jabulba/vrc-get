/*
 * Copyright (c) 2023 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! Validation of a project folder name before creating a project.

use serde::Serialize;

#[derive(Serialize)]
pub enum TauriProjectDirCheckResult {
    // path related
    InvalidNameForFolderName,
    MayCompatibilityProblem,
    WideChar,

    AlreadyExists,
    Ok,
}

static WINDOWS_RESERVED_NAMES: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM0", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7",
    "COM8", "COM9", "LPT0", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

static WINDOWS_RESERVED_CHARS: &[char] = &['/', '\\', '<', '>', ':', '"', '|', '?', '*'];

pub fn check_project_name(base_path: &str, project_name: &str) -> TauriProjectDirCheckResult {
    let project_name = project_name.trim();
    let project_name_upper = project_name.to_ascii_uppercase();

    if project_name.is_empty()
        || project_name.len() > 255
        || WINDOWS_RESERVED_NAMES.contains(&project_name_upper.as_str())
        || project_name.contains(WINDOWS_RESERVED_CHARS)
    {
        return TauriProjectDirCheckResult::InvalidNameForFolderName;
    }

    let path = std::path::Path::new(base_path).join(project_name);
    if path.exists() {
        return TauriProjectDirCheckResult::AlreadyExists;
    }

    if cfg!(target_os = "windows") {
        if project_name.contains('%') {
            return TauriProjectDirCheckResult::MayCompatibilityProblem;
        }

        if project_name.chars().any(|c| c as u32 > 0x7F) {
            return TauriProjectDirCheckResult::WideChar;
        }
    }

    TauriProjectDirCheckResult::Ok
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_windows_reserved_names_and_chars() {
        let base = tempfile::tempdir().unwrap();
        let base = base.path().to_str().unwrap();

        assert!(matches!(
            check_project_name(base, "CON"),
            TauriProjectDirCheckResult::InvalidNameForFolderName
        ));
        assert!(matches!(
            check_project_name(base, "com1"),
            TauriProjectDirCheckResult::InvalidNameForFolderName
        ));
        assert!(matches!(
            check_project_name(base, "a/b"),
            TauriProjectDirCheckResult::InvalidNameForFolderName
        ));
        assert!(matches!(
            check_project_name(base, ""),
            TauriProjectDirCheckResult::InvalidNameForFolderName
        ));
        assert!(matches!(
            check_project_name(base, &"a".repeat(256)),
            TauriProjectDirCheckResult::InvalidNameForFolderName
        ));
    }

    #[test]
    fn reports_existing_project() {
        let temporary_directory = tempfile::tempdir().unwrap();
        std::fs::create_dir(temporary_directory.path().join("Existing")).unwrap();
        let base = temporary_directory.path().to_str().unwrap();

        assert!(matches!(
            check_project_name(base, "Existing"),
            TauriProjectDirCheckResult::AlreadyExists
        ));
        assert!(matches!(
            check_project_name(base, "NewProject"),
            TauriProjectDirCheckResult::Ok
        ));
    }
}
