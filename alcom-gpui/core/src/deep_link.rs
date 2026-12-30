/*
 * Copyright (c) 2023 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! Parsing of `vcc://` / `alcom://` deep links and the pending-add-repository queue.
//!
//! Delivering the parsed links to the UI (emitting events, protocol registration,
//! file imports) stays in the GUI layer.

use indexmap::IndexMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use url::{Host, Url};

#[derive(Debug, Eq, PartialEq)]
pub enum DeepLink {
    AddRepository(AddRepositoryInfo),
}

/// The URL schemes ALCOM's deep links use.
fn is_deep_link_scheme(scheme: &str) -> bool {
    scheme == "vcc" || scheme == "alcom"
}

pub fn parse_deep_link(deep_link: Url) -> Option<DeepLink> {
    let result = parse_add_repository_link(&deep_link);
    if result.is_none() {
        // Link query strings may contain private request headers.
        log::error!("Invalid repository link");
    }
    result.map(DeepLink::AddRepository)
}

/// Also used while typing or previewing an import, where incomplete links
/// are normal and validation must not emit log messages.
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

static PENDING_ADD_REPOSITORY: Mutex<Vec<AddRepositoryInfo>> = Mutex::new(Vec::new());

/// Queues a parsed add-repository deep link for the UI to pick up.
pub fn push_pending_add_repository(info: AddRepositoryInfo) {
    PENDING_ADD_REPOSITORY.lock().unwrap().push(info);
}

/// Takes the most recently queued add-repository deep link, if any.
pub fn take_pending_add_repository() -> Option<AddRepositoryInfo> {
    PENDING_ADD_REPOSITORY.lock().unwrap().pop()
}

/// Whether any add-repository deep link is queued.
pub fn has_pending_add_repository() -> bool {
    !PENDING_ADD_REPOSITORY.lock().unwrap().is_empty()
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
    /// A `vcc://` or `alcom://` URL; deliver it through [`parse_deep_link`].
    Url(Url),
    /// An existing `.alcomtemplate` file.
    TemplateFile(PathBuf),
    /// An existing `.alcomrepositories` file.
    RepositoriesFile(PathBuf),
}

/// Whether `arg` looks like a deep link: a `vcc://`/`alcom://` URL prefix or a
/// known file-association extension suffix (case-insensitive).
pub fn is_deep_link_arg(arg: &str) -> bool {
    arg.starts_with("vcc://")
        || arg.starts_with("alcom://")
        || ends_with_ignore_ascii_case(arg, ".alcomtemplate")
        || ends_with_ignore_ascii_case(arg, ".alcomrepositories")
}

fn ends_with_ignore_ascii_case(s: &str, suffix: &str) -> bool {
    s.len() >= suffix.len() && s[s.len() - suffix.len()..].eq_ignore_ascii_case(suffix)
}

/// Classifies a command-line argument: a `vcc://`/`alcom://` URL, or an
/// existing file with a known file-association extension.
pub fn classify_cli_arg(arg: &str) -> Option<DeepLinkInput> {
    if let Ok(url) = Url::parse(arg)
        && is_deep_link_scheme(url.scheme())
    {
        return Some(DeepLinkInput::Url(url));
    }
    if std::fs::exists(arg).unwrap_or(false) {
        let path = Path::new(arg);
        match file_kind(path) {
            Some(DeepLinkFileKind::Template) => {
                return Some(DeepLinkInput::TemplateFile(path.to_owned()));
            }
            Some(DeepLinkFileKind::Repositories) => {
                return Some(DeepLinkInput::RepositoriesFile(path.to_owned()));
            }
            None => {}
        }
    }
    None
}

/// What the UI should do with the deep-link-related command-line arguments.
#[derive(Debug, Clone, Eq, PartialEq)]
pub enum CliDeepLinkAction {
    /// Deliver the classified input to the UI.
    Deliver(DeepLinkInput),
    /// An argument looked like a deep link but could not be resolved.
    InvalidDeepLink(String),
    /// The `link` command was given without a URL argument.
    MissingLinkUrl,
    /// The first argument is not a known command.
    UnknownCommand(String),
}

/// Interprets the deep-link-related command-line arguments (`argv[1..]`).
pub fn cli_deep_link_action(args: &[String]) -> Option<CliDeepLinkAction> {
    let first = args.first()?;

    if args.len() == 1 && is_deep_link_arg(first) {
        // a single argument; it might be a deep link
        return Some(classify_or_invalid(first));
    }

    if first == "link" {
        let Some(url) = args.get(1) else {
            return Some(CliDeepLinkAction::MissingLinkUrl);
        };
        return Some(classify_or_invalid(url));
    }

    Some(CliDeepLinkAction::UnknownCommand(first.clone()))
}

fn classify_or_invalid(arg: &str) -> CliDeepLinkAction {
    match classify_cli_arg(arg) {
        Some(input) => CliDeepLinkAction::Deliver(input),
        None => CliDeepLinkAction::InvalidDeepLink(arg.to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use url::Url;

    #[test]
    fn parse_add_repo() {
        let deep_link =
            parse_deep_link(Url::parse("vcc://vpm/addRepo?url=https://example.com").unwrap())
                .unwrap();
        assert_eq!(
            deep_link,
            DeepLink::AddRepository(AddRepositoryInfo {
                url: Url::parse("https://example.com").unwrap(),
                headers: IndexMap::new(),
            })
        );

        let deep_link = parse_deep_link(
            Url::parse("vcc://vpm/addRepo?url=https%3A%2F%2Fvpm.anatawa12.com%2Fvpm.json").unwrap(),
        )
        .unwrap();
        assert_eq!(
            deep_link,
            DeepLink::AddRepository(AddRepositoryInfo {
                url: Url::parse("https://vpm.anatawa12.com/vpm.json").unwrap(),
                headers: IndexMap::new(),
            })
        );

        let deep_link = parse_deep_link(
            Url::parse("vcc://vpm/addRepo?url=https%3A%2F%2Fvpm.anatawa12.com%2Fvpm.json&headers[]=Authorization:test").unwrap()).unwrap();
        assert_eq!(
            deep_link,
            DeepLink::AddRepository(AddRepositoryInfo {
                url: Url::parse("https://vpm.anatawa12.com/vpm.json").unwrap(),
                headers: {
                    let mut map = IndexMap::new();
                    map.insert("Authorization".to_string(), "test".to_string());
                    map
                },
            })
        );
    }

    #[test]
    fn parses_add_repo_with_alcom_scheme() {
        let deep_link =
            parse_deep_link(Url::parse("alcom://vpm/addRepo?url=https://example.com").unwrap())
                .unwrap();
        assert_eq!(
            deep_link,
            DeepLink::AddRepository(AddRepositoryInfo {
                url: Url::parse("https://example.com").unwrap(),
                headers: IndexMap::new(),
            })
        );
    }

    #[test]
    fn rejects_links_with_unknown_scheme() {
        assert_eq!(
            parse_deep_link(Url::parse("https://vpm/addRepo?url=https://example.com").unwrap()),
            None
        );
    }

    #[test]
    fn rejects_links_with_unknown_host() {
        assert_eq!(
            parse_deep_link(Url::parse("vcc://example/addRepo?url=https://example.com").unwrap()),
            None
        );
    }

    #[test]
    fn rejects_links_with_unknown_path() {
        assert_eq!(
            parse_deep_link(Url::parse("vcc://vpm/removeRepo?url=https://example.com").unwrap()),
            None
        );
    }

    #[test]
    fn rejects_add_repo_without_url_parameter() {
        assert_eq!(
            parse_deep_link(Url::parse("vcc://vpm/addRepo").unwrap()),
            None
        );
    }

    #[test]
    fn rejects_add_repo_with_duplicate_url_parameter() {
        assert_eq!(
            parse_deep_link(
                Url::parse("vcc://vpm/addRepo?url=https://a.com&url=https://b.com").unwrap()
            ),
            None
        );
    }

    #[test]
    fn rejects_add_repo_with_non_http_url_parameter() {
        assert_eq!(
            parse_deep_link(Url::parse("vcc://vpm/addRepo?url=ftp://example.com").unwrap()),
            None
        );
    }

    #[test]
    fn rejects_add_repo_with_unparsable_url_parameter() {
        assert_eq!(
            parse_deep_link(Url::parse("vcc://vpm/addRepo?url=not%20a%20url").unwrap()),
            None
        );
    }

    #[test]
    fn rejects_header_without_colon() {
        assert_eq!(
            parse_deep_link(
                Url::parse("vcc://vpm/addRepo?url=https://example.com&headers[]=NoColon").unwrap()
            ),
            None
        );
    }

    #[test]
    fn splits_header_value_at_first_colon() {
        let deep_link = parse_deep_link(
            Url::parse("vcc://vpm/addRepo?url=https://example.com&headers[]=Authorization:Basic:x")
                .unwrap(),
        )
        .unwrap();
        let DeepLink::AddRepository(info) = deep_link;
        let mut expected = IndexMap::new();
        expected.insert("Authorization".to_string(), "Basic:x".to_string());
        assert_eq!(info.headers, expected);
    }

    #[test]
    fn parses_multiple_headers() {
        let deep_link = parse_deep_link(
            Url::parse(
                "vcc://vpm/addRepo?url=https://example.com&headers[]=Authorization:t1&headers[]=X-Other:t2",
            )
            .unwrap(),
        )
        .unwrap();
        let DeepLink::AddRepository(info) = deep_link;
        let mut expected = IndexMap::new();
        expected.insert("Authorization".to_string(), "t1".to_string());
        expected.insert("X-Other".to_string(), "t2".to_string());
        assert_eq!(info.headers, expected);
    }

    #[test]
    fn ignores_unknown_query_parameters() {
        let deep_link = parse_deep_link(
            Url::parse("vcc://vpm/addRepo?url=https://example.com&unknown=1").unwrap(),
        )
        .unwrap();
        assert_eq!(
            deep_link,
            DeepLink::AddRepository(AddRepositoryInfo {
                url: Url::parse("https://example.com").unwrap(),
                headers: IndexMap::new(),
            })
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

    #[test]
    fn detects_deep_link_url_arguments() {
        assert!(is_deep_link_arg(
            "vcc://vpm/addRepo?url=https://example.com"
        ));
        assert!(is_deep_link_arg(
            "alcom://vpm/addRepo?url=https://example.com"
        ));
    }

    #[test]
    fn url_scheme_detection_is_case_sensitive() {
        assert!(!is_deep_link_arg("VCC://vpm/addRepo"));
    }

    #[test]
    fn detects_known_file_arguments() {
        assert!(is_deep_link_arg("/tmp/x.alcomtemplate"));
        assert!(is_deep_link_arg("/tmp/x.alcomrepositories"));
        assert!(is_deep_link_arg("/tmp/x.ALCOMTemplate"));
    }

    #[test]
    fn rejects_other_arguments_as_deep_links() {
        assert!(!is_deep_link_arg("/tmp/x.txt"));
        assert!(!is_deep_link_arg("https://example.com"));
        assert!(!is_deep_link_arg("alcomtemplate"));
        assert!(!is_deep_link_arg(""));
    }

    #[test]
    fn classifies_url_arguments() {
        assert_eq!(
            classify_cli_arg("vcc://vpm/addRepo?url=https://example.com"),
            Some(DeepLinkInput::Url(
                Url::parse("vcc://vpm/addRepo?url=https://example.com").unwrap()
            ))
        );
        assert_eq!(
            classify_cli_arg("alcom://vpm/addRepo?url=https://example.com"),
            Some(DeepLinkInput::Url(
                Url::parse("alcom://vpm/addRepo?url=https://example.com").unwrap()
            ))
        );
    }

    #[test]
    fn classifies_existing_file_arguments() {
        let dir = tempfile::tempdir().unwrap();
        let template = dir.path().join("t.alcomtemplate");
        std::fs::write(&template, b"").unwrap();
        let repositories = dir.path().join("r.alcomrepositories");
        std::fs::write(&repositories, b"").unwrap();
        assert_eq!(
            classify_cli_arg(template.to_str().unwrap()),
            Some(DeepLinkInput::TemplateFile(template.clone()))
        );
        assert_eq!(
            classify_cli_arg(repositories.to_str().unwrap()),
            Some(DeepLinkInput::RepositoriesFile(repositories))
        );
    }

    #[test]
    fn rejects_nonexistent_file_arguments() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("missing.alcomtemplate");
        assert_eq!(classify_cli_arg(missing.to_str().unwrap()), None);
    }

    #[test]
    fn rejects_plain_arguments() {
        assert_eq!(classify_cli_arg("hello"), None);
        assert_eq!(
            classify_cli_arg("https://example.com/x.alcomtemplate"),
            None
        );
    }

    #[test]
    fn empty_arguments_produce_no_action() {
        assert_eq!(cli_deep_link_action(&[]), None);
    }

    #[test]
    fn delivers_single_deep_link_argument() {
        assert_eq!(
            cli_deep_link_action(&["vcc://vpm/addRepo?url=https://example.com".to_string()]),
            Some(CliDeepLinkAction::Deliver(DeepLinkInput::Url(
                Url::parse("vcc://vpm/addRepo?url=https://example.com").unwrap()
            )))
        );
    }

    #[test]
    fn delivers_single_file_argument() {
        let dir = tempfile::tempdir().unwrap();
        let template = dir.path().join("t.alcomtemplate");
        std::fs::write(&template, b"").unwrap();
        assert_eq!(
            cli_deep_link_action(&[template.to_str().unwrap().to_string()]),
            Some(CliDeepLinkAction::Deliver(DeepLinkInput::TemplateFile(
                template
            )))
        );
    }

    #[test]
    fn reports_unresolvable_deep_link_argument_as_invalid() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("missing.alcomtemplate");
        let arg = missing.to_str().unwrap().to_string();
        let action = cli_deep_link_action(std::slice::from_ref(&arg));
        assert_eq!(action, Some(CliDeepLinkAction::InvalidDeepLink(arg)));
    }

    #[test]
    fn link_command_requires_url() {
        assert_eq!(
            cli_deep_link_action(&["link".to_string()]),
            Some(CliDeepLinkAction::MissingLinkUrl)
        );
    }

    #[test]
    fn link_command_delivers_url() {
        assert_eq!(
            cli_deep_link_action(&[
                "link".to_string(),
                "vcc://vpm/addRepo?url=https://example.com".to_string()
            ]),
            Some(CliDeepLinkAction::Deliver(DeepLinkInput::Url(
                Url::parse("vcc://vpm/addRepo?url=https://example.com").unwrap()
            )))
        );
    }

    #[test]
    fn link_command_ignores_extra_arguments() {
        assert!(matches!(
            cli_deep_link_action(&[
                "link".to_string(),
                "alcom://vpm/addRepo?url=https://example.com".to_string(),
                "extra".to_string(),
            ]),
            Some(CliDeepLinkAction::Deliver(DeepLinkInput::Url(_)))
        ));
    }

    #[test]
    fn reports_unknown_commands() {
        assert_eq!(
            cli_deep_link_action(&["foobar".to_string()]),
            Some(CliDeepLinkAction::UnknownCommand("foobar".to_string()))
        );
        assert_eq!(
            cli_deep_link_action(&["foobar".to_string(), "x".to_string()]),
            Some(CliDeepLinkAction::UnknownCommand("foobar".to_string()))
        );
    }

    #[test]
    fn deep_link_argument_with_extra_arguments_is_unknown_command() {
        // the bare deep-link form is only honored as the single-argument form
        assert_eq!(
            cli_deep_link_action(&["vcc://vpm".to_string(), "extra".to_string()]),
            Some(CliDeepLinkAction::UnknownCommand("vcc://vpm".to_string()))
        );
    }
}
