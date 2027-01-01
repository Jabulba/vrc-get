/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! Normalize startup, forwarded and platform arguments before the workspace
//! opens a review. No URL is fetched and no file is read during classification.

use alcom_core::deep_link::{DeepLinkFileKind, DeepLinkInput, file_kind};
use std::path::{Path, PathBuf};
use url::Url;

/// Resolve relative file names in the launching process, before forwarding.
pub fn resolve_file_arguments(args: &mut [String]) {
    for arg in args {
        let path = Path::new(arg);
        if path.is_relative()
            && file_kind(path).is_some()
            && Url::parse(arg).is_err()
            && let Ok(path) = std::path::absolute(path)
        {
            *arg = path.to_string_lossy().into_owned();
        }
    }
}

pub(crate) fn file_input(path: PathBuf) -> Option<DeepLinkInput> {
    match file_kind(&path)? {
        DeepLinkFileKind::Repositories => Some(DeepLinkInput::RepositoriesFile(path)),
        DeepLinkFileKind::Template => Some(DeepLinkInput::TemplateFile(path)),
    }
}

fn classify(arg: &str) -> Option<DeepLinkInput> {
    if !Path::new(arg).is_absolute()
        && let Ok(url) = Url::parse(arg)
    {
        return match url.scheme() {
            "vcc" | "alcom" => Some(DeepLinkInput::Url(url)),
            "file" if matches!(url.host_str(), None | Some("localhost")) => {
                file_input(url.to_file_path().ok()?)
            }
            _ => None,
        };
    }
    file_input(PathBuf::from(arg))
}

/// A platform open may contain multiple files or links. The explicit
/// `link <url>` command consumes its first operand, as in ALCOM.
pub fn classify_args(args: &[String]) -> Vec<DeepLinkInput> {
    if args.first().is_some_and(|s| s == "link") {
        return args.get(1).and_then(|s| classify(s)).into_iter().collect();
    }
    args.iter().filter_map(|s| classify(s)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The core seam: every CLI-argument form classifies into the same
    /// [`DeepLinkInput`] the delivery pipeline consumes — `vcc://` and
    /// `alcom://` URLs (bare and behind `link`), and the two file-association
    /// extensions.
    #[test]
    fn cli_argument_forms_classify_into_deep_link_inputs() {
        let vcc = "vcc://vpm/addRepo?url=https://example.com".to_string();
        assert_eq!(
            classify_args(std::slice::from_ref(&vcc)),
            vec![DeepLinkInput::Url(Url::parse(&vcc).unwrap())]
        );
        // The alcom:// scheme behaves the same.
        let alcom = "alcom://vpm/addRepo?url=https://example.com".to_string();
        assert_eq!(
            classify_args(std::slice::from_ref(&alcom)),
            vec![DeepLinkInput::Url(Url::parse(&alcom).unwrap())]
        );
        // The `link` subcommand form works too.
        assert_eq!(
            classify_args(&["link".to_string(), vcc.clone(), alcom.clone()]),
            vec![DeepLinkInput::Url(Url::parse(&vcc).unwrap())]
        );

        // File associations use extensions. The review reads the files later.
        let dir = tempfile::tempdir().unwrap();
        let repositories = dir.path().join("repos.alcomrepositories");
        std::fs::write(&repositories, "[]").unwrap();
        assert_eq!(
            classify_args(&[repositories.to_string_lossy().into_owned()]),
            vec![DeepLinkInput::RepositoriesFile(repositories.clone())]
        );
        let template = dir.path().join("template.alcomtemplate");
        std::fs::write(&template, b"").unwrap();
        assert_eq!(
            classify_args(&[template.to_string_lossy().into_owned()]),
            vec![DeepLinkInput::TemplateFile(template.clone())]
        );
        // The extensions are the ones the core recognizes.
        assert_eq!(
            file_kind(Path::new("a.alcomrepositories")),
            Some(DeepLinkFileKind::Repositories)
        );
        assert_eq!(
            file_kind(Path::new("a.alcomtemplate")),
            Some(DeepLinkFileKind::Template)
        );
    }

    /// Invalid, unknown, missing, and empty arguments are never
    /// delivered.
    #[test]
    fn non_deep_link_arguments_are_not_classified() {
        // A malformed deep link (looks like one, resolves to nothing).
        assert!(classify_args(&["vcc://host with space".to_string()]).is_empty());
        // An unknown command.
        assert!(classify_args(&["frobnicate".to_string()]).is_empty());
        // `link` without a URL.
        assert!(classify_args(&["link".to_string()]).is_empty());
        // No arguments at all.
        assert!(classify_args(&[]).is_empty());
    }

    #[test]
    fn local_file_urls_and_relative_paths_survive_forwarding() {
        let mut args = vec![
            "a space/日本語.ALCOMTEMPLATE".to_owned(),
            "b.alcomrepositories".to_owned(),
        ];
        let paths = args
            .iter()
            .map(|s| std::env::current_dir().unwrap().join(s))
            .collect::<Vec<_>>();
        resolve_file_arguments(&mut args);
        let urls = paths
            .iter()
            .map(|p| Url::from_file_path(p).unwrap().to_string())
            .collect::<Vec<_>>();
        let expected = vec![
            DeepLinkInput::TemplateFile(paths[0].clone()),
            DeepLinkInput::RepositoriesFile(paths[1].clone()),
        ];
        assert_eq!(classify_args(&args), expected);
        assert_eq!(classify_args(&urls), expected);
        assert!(
            classify_args(&[
                "https://example.org/a.alcomtemplate".into(),
                "file://remote/b.alcomrepositories".into()
            ])
            .is_empty()
        );
    }
}
