/*
 * Copyright (c) 2023 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! Parse repository links and recognize file associations for the native app.
//!
//! Delivering the parsed links to the UI (emitting events, protocol registration,
//! file imports) stays in the GUI layer.

use indexmap::IndexMap;
use std::path::{Path, PathBuf};
use url::{Host, Url};

/// The URL schemes ALCOM's deep links use.
fn is_deep_link_scheme(scheme: &str) -> bool {
    scheme == "vcc" || scheme == "alcom"
}

/// Validate without logging. Links can contain private request headers.
pub fn parse_add_repository_link(link: &Url) -> Option<AddRepositoryInfo> {
    if !is_deep_link_scheme(link.scheme())
        || link.host() != Some(Host::Domain("vpm"))
        || link.path() != "/addRepo"
    {
        return None;
    }
    let mut url = None;
    let mut headers = IndexMap::new();
    for (key, value) in link.query_pairs() {
        match key.as_ref() {
            "url" => {
                if url.is_some() {
                    return None;
                }
                let parsed = Url::parse(&value).ok()?;
                if !matches!(parsed.scheme(), "http" | "https") {
                    return None;
                }
                url = Some(parsed);
            }
            "headers[]" => {
                let (name, value) = value.split_once(':')?;
                headers.insert(name.to_string(), value.to_string());
            }
            _ => {}
        }
    }
    Some(AddRepositoryInfo { url: url?, headers })
}

#[derive(serde::Serialize, Debug, Eq, PartialEq)]
pub struct AddRepositoryInfo {
    url: Url,
    headers: IndexMap<String, String>,
}

impl AddRepositoryInfo {
    /// The repository URL parsed from the deep link.
    pub fn url(&self) -> &Url {
        &self.url
    }

    /// The request headers parsed from the deep link (empty when it carried
    /// none). Delivery passes these through to the repository operations.
    pub fn headers(&self) -> &IndexMap<String, String> {
        &self.headers
    }
}

/// File types recognized by ALCOM's file associations.
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum DeepLinkFileKind {
    /// A `.alcomtemplate` project template file.
    Template,
    /// A `.alcomrepositories` repository list file.
    Repositories,
}

/// Classifies `path` by its file-association extension, case-insensitively.
pub fn file_kind(path: &Path) -> Option<DeepLinkFileKind> {
    let extension = path.extension()?;
    if extension.eq_ignore_ascii_case("alcomtemplate") {
        Some(DeepLinkFileKind::Template)
    } else if extension.eq_ignore_ascii_case("alcomrepositories") {
        Some(DeepLinkFileKind::Repositories)
    } else {
        None
    }
}

/// A deep-link-related input, classified for delivery by the UI layer.
#[derive(Debug, Clone, Eq, PartialEq)]
pub enum DeepLinkInput {
    /// A `vcc://` or `alcom://` URL; deliver it through [`parse_add_repository_link`].
    Url(Url),
    /// An existing `.alcomtemplate` file.
    TemplateFile(PathBuf),
    /// An existing `.alcomrepositories` file.
    RepositoriesFile(PathBuf),
}
#[cfg(test)]
mod tests {
    use super::*;
    use url::Url;

    #[test]
    fn parse_add_repo() {
        let deep_link = parse_add_repository_link(
            &Url::parse("vcc://vpm/addRepo?url=https://example.com").unwrap(),
        )
        .unwrap();
        assert_eq!(
            deep_link,
            AddRepositoryInfo {
                url: Url::parse("https://example.com").unwrap(),
                headers: IndexMap::new(),
            }
        );

        let deep_link = parse_add_repository_link(
            &Url::parse("vcc://vpm/addRepo?url=https%3A%2F%2Fvpm.anatawa12.com%2Fvpm.json")
                .unwrap(),
        )
        .unwrap();
        assert_eq!(
            deep_link,
            AddRepositoryInfo {
                url: Url::parse("https://vpm.anatawa12.com/vpm.json").unwrap(),
                headers: IndexMap::new(),
            }
        );

        let deep_link = parse_add_repository_link(&Url::parse("vcc://vpm/addRepo?url=https%3A%2F%2Fvpm.anatawa12.com%2Fvpm.json&headers[]=Authorization:test").unwrap()).unwrap();
        assert_eq!(
            deep_link,
            AddRepositoryInfo {
                url: Url::parse("https://vpm.anatawa12.com/vpm.json").unwrap(),
                headers: {
                    let mut map = IndexMap::new();
                    map.insert("Authorization".to_string(), "test".to_string());
                    map
                },
            }
        );
    }

    #[test]
    fn parses_add_repo_with_alcom_scheme() {
        let deep_link = parse_add_repository_link(
            &Url::parse("alcom://vpm/addRepo?url=https://example.com").unwrap(),
        )
        .unwrap();
        assert_eq!(
            deep_link,
            AddRepositoryInfo {
                url: Url::parse("https://example.com").unwrap(),
                headers: IndexMap::new(),
            }
        );
    }

    #[test]
    fn rejects_links_with_unknown_scheme() {
        assert_eq!(
            parse_add_repository_link(
                &Url::parse("https://vpm/addRepo?url=https://example.com").unwrap()
            ),
            None
        );
    }

    #[test]
    fn rejects_links_with_unknown_host() {
        assert_eq!(
            parse_add_repository_link(
                &Url::parse("vcc://example/addRepo?url=https://example.com").unwrap()
            ),
            None
        );
    }

    #[test]
    fn rejects_links_with_unknown_path() {
        assert_eq!(
            parse_add_repository_link(
                &Url::parse("vcc://vpm/removeRepo?url=https://example.com").unwrap()
            ),
            None
        );
    }

    #[test]
    fn rejects_add_repo_without_url_parameter() {
        assert_eq!(
            parse_add_repository_link(&Url::parse("vcc://vpm/addRepo").unwrap()),
            None
        );
    }

    #[test]
    fn rejects_add_repo_with_duplicate_url_parameter() {
        assert_eq!(
            parse_add_repository_link(
                &Url::parse("vcc://vpm/addRepo?url=https://a.com&url=https://b.com").unwrap()
            ),
            None
        );
    }

    #[test]
    fn rejects_add_repo_with_non_http_url_parameter() {
        assert_eq!(
            parse_add_repository_link(
                &Url::parse("vcc://vpm/addRepo?url=ftp://example.com").unwrap()
            ),
            None
        );
    }

    #[test]
    fn rejects_add_repo_with_unparsable_url_parameter() {
        assert_eq!(
            parse_add_repository_link(&Url::parse("vcc://vpm/addRepo?url=not%20a%20url").unwrap()),
            None
        );
    }

    #[test]
    fn rejects_header_without_colon() {
        assert_eq!(
            parse_add_repository_link(
                &Url::parse("vcc://vpm/addRepo?url=https://example.com&headers[]=NoColon").unwrap()
            ),
            None
        );
    }

    #[test]
    fn splits_header_value_at_first_colon() {
        let info = parse_add_repository_link(
            &Url::parse(
                "vcc://vpm/addRepo?url=https://example.com&headers[]=Authorization:Basic:x",
            )
            .unwrap(),
        )
        .unwrap();
        let mut expected = IndexMap::new();
        expected.insert("Authorization".to_string(), "Basic:x".to_string());
        assert_eq!(info.headers, expected);
    }

    #[test]
    fn parses_multiple_headers() {
        let info = parse_add_repository_link(&Url::parse(
                "vcc://vpm/addRepo?url=https://example.com&headers[]=Authorization:t1&headers[]=X-Other:t2",
            )
            .unwrap(),
        )
        .unwrap();
        let mut expected = IndexMap::new();
        expected.insert("Authorization".to_string(), "t1".to_string());
        expected.insert("X-Other".to_string(), "t2".to_string());
        assert_eq!(info.headers, expected);
    }

    #[test]
    fn ignores_unknown_query_parameters() {
        let deep_link = parse_add_repository_link(
            &Url::parse("vcc://vpm/addRepo?url=https://example.com&unknown=1").unwrap(),
        )
        .unwrap();
        assert_eq!(
            deep_link,
            AddRepositoryInfo {
                url: Url::parse("https://example.com").unwrap(),
                headers: IndexMap::new(),
            }
        );
    }

    #[test]
    fn recognizes_file_association_extensions() {
        assert_eq!(
            file_kind(Path::new("template.alcomtemplate")),
            Some(DeepLinkFileKind::Template)
        );
        assert_eq!(
            file_kind(Path::new("repositories.alcomrepositories")),
            Some(DeepLinkFileKind::Repositories)
        );
    }

    #[test]
    fn file_association_extensions_are_case_insensitive() {
        assert_eq!(
            file_kind(Path::new("Template.ALCOMTemplate")),
            Some(DeepLinkFileKind::Template)
        );
        assert_eq!(
            file_kind(Path::new("Repositories.AlcomRepositories")),
            Some(DeepLinkFileKind::Repositories)
        );
    }

    #[test]
    fn rejects_other_file_extensions() {
        assert_eq!(file_kind(Path::new("project.unitypackage")), None);
        assert_eq!(file_kind(Path::new("no-extension")), None);
    }
}
