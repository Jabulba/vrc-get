// SPDX-License-Identifier: MPL-2.0

//! Default project-root cover discovery (`cover.<ext>`, case-insensitive).

use std::{
    collections::HashMap,
    ffi::OsStr,
    path::{Path, PathBuf},
    time::SystemTime,
};

/// Image extensions GPUI's `ImageAssetLoader` can decode, in preference order
/// when a project root contains more than one matching `cover.*` file.
const COVER_EXTENSIONS: &[&str] = &[
    "png", "webp", "jpg", "jpeg", "gif", "svg", "bmp", "tif", "tiff", "ico", "qoi", "tga", "dds",
    "hdr", "exr", "pbm", "pam", "ppm", "pgm", "ff", "farbfeld",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::projects_view) struct DiscoveredCover {
    pub(super) path: PathBuf,
    modified: Option<SystemTime>,
    len: u64,
}

impl DiscoveredCover {
    pub(super) fn edited_in_place(&self, next: &Self) -> bool {
        self.path == next.path && (self.modified != next.modified || self.len != next.len)
    }
}

fn cover_extension_rank(file_name: &OsStr) -> Option<usize> {
    let name = file_name.to_str()?;
    let (stem, ext) = name.rsplit_once('.')?;
    if !stem.eq_ignore_ascii_case("cover") {
        return None;
    }
    COVER_EXTENSIONS
        .iter()
        .position(|supported| ext.eq_ignore_ascii_case(supported))
}

/// Finds a `cover.<ext>` image file in the root of `dir` (case-insensitive).
/// Follows symlinks to regular files and ignores subdirectories or non-image files.
pub(super) fn find_project_cover(dir: &Path) -> Option<DiscoveredCover> {
    let entries = std::fs::read_dir(dir).ok()?;
    let mut best: Option<((usize, bool, String), DiscoveredCover)> = None;
    for entry in entries.flatten() {
        let file_name = entry.file_name();
        let Some(rank) = cover_extension_rank(&file_name) else {
            continue;
        };
        let path = entry.path();
        let Ok(meta) = std::fs::metadata(&path) else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let name = file_name.to_string_lossy().into_owned();
        let key = (rank, name != name.to_ascii_lowercase(), name);
        if best.as_ref().is_none_or(|(best_key, _)| key < *best_key) {
            best = Some((
                key,
                DiscoveredCover {
                    path,
                    modified: meta.modified().ok(),
                    len: meta.len(),
                },
            ));
        }
    }
    best.map(|(_, cover)| cover)
}

pub(in crate::projects_view) fn scan_project_covers(
    paths: &[String],
) -> HashMap<String, DiscoveredCover> {
    paths
        .iter()
        .filter_map(|path| find_project_cover(Path::new(path)).map(|cover| (path.clone(), cover)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_case_insensitive_cover_images_and_ignores_other_files() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("cover.txt"), b"not an image").unwrap();
        std::fs::write(dir.path().join("cover.png.meta"), b"unity meta").unwrap();
        std::fs::write(dir.path().join("my_cover.png"), b"other").unwrap();
        std::fs::create_dir(dir.path().join("cover.png")).unwrap();
        std::fs::create_dir(dir.path().join("Assets")).unwrap();
        std::fs::write(dir.path().join("Assets/cover.jpg"), b"nested").unwrap();
        assert_eq!(find_project_cover(dir.path()), None);

        let cover = dir.path().join("CoVeR.WeBp");
        std::fs::write(&cover, b"webp").unwrap();
        let found = find_project_cover(dir.path()).unwrap();
        assert_eq!(found.path, cover);
    }

    #[test]
    fn prefers_higher_priority_extensions_and_lowercase_name() {
        let dir = tempfile::tempdir().unwrap();
        let jpg = dir.path().join("cover.JPG");
        std::fs::write(&jpg, b"jpg").unwrap();
        assert_eq!(find_project_cover(dir.path()).unwrap().path, jpg);

        let upper_png = dir.path().join("Cover.PNG");
        std::fs::write(&upper_png, b"png").unwrap();
        assert_eq!(find_project_cover(dir.path()).unwrap().path, upper_png);

        #[cfg(target_os = "linux")]
        {
            let lower_png = dir.path().join("cover.png");
            std::fs::write(&lower_png, b"png2").unwrap();
            assert_eq!(find_project_cover(dir.path()).unwrap().path, lower_png);
        }
    }

    #[test]
    fn missing_directory_returns_none() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(find_project_cover(&dir.path().join("does-not-exist")), None);
    }
}
