/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL-2.0.
 */

//! The repositories tab's behaviour contracts, ported from
//! `vrc-get-gui/app/_main/packages/repositories/`: the built-in rows, the
//! search filter, the drag-reorder payload, the visibility toggle's command
//! mapping, the add-repository dialog's header validation and download
//! outcome mapping, and the import flow's entry mapping.
//!
//! Every function here is pure so the contract tests pin the old UI's
//! algebra without a window; the screen ([`super::PackagesScreen`]) and the
//! render layer compose these with the core operations.

use alcom_core::operations::packages::{
    TauriDownloadRepository, TauriDuplicatedReason, TauriRepositoryDescriptor, TauriUserRepository,
};
use indexmap::IndexMap;

/// The built-in official repository's id (the old UI's
/// `repoId={"com.vrchat.repos.official"}`).
pub const OFFICIAL_REPO_ID: &str = "com.vrchat.repos.official";
/// The built-in official repository's URL.
pub const OFFICIAL_REPO_URL: &str = "https://packages.vrchat.com/official?download";
/// The built-in curated repository's id.
pub const CURATED_REPO_ID: &str = "com.vrchat.repos.curated";
/// The built-in curated repository's URL.
pub const CURATED_REPO_URL: &str = "https://packages.vrchat.com/curated?download";
/// The official repository's localized name key.
pub const OFFICIAL_NAME_KEY: &str = "vpm repositories:source:official";
/// The curated repository's localized name key.
pub const CURATED_NAME_KEY: &str = "vpm repositories:source:curated";

/// One built-in (official/curated) row: the old UI renders the two
/// hardcoded rows above the user repositories when the corresponding
/// setting enables them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BuiltinRepository {
    /// The row's repository id.
    pub repo_id: &'static str,
    /// The row's URL.
    pub url: &'static str,
    /// The locale key of the localized display name.
    pub name_key: &'static str,
}

/// The built-in rows in the old UI's order, gated on the two settings
/// (`useOfficialRepository` / `useCuratedRepository`, both defaulting to
/// true on the load side).
pub fn builtin_repositories(use_official: bool, use_curated: bool) -> Vec<BuiltinRepository> {
    let mut rows = Vec::with_capacity(2);
    if use_official {
        rows.push(BuiltinRepository {
            repo_id: OFFICIAL_REPO_ID,
            url: OFFICIAL_REPO_URL,
            name_key: OFFICIAL_NAME_KEY,
        });
    }
    if use_curated {
        rows.push(BuiltinRepository {
            repo_id: CURATED_REPO_ID,
            url: CURATED_REPO_URL,
            name_key: CURATED_NAME_KEY,
        });
    }
    rows
}

/// Whether the 1px separator row renders between the built-in rows and the
/// user rows (the old `(useOfficialRepository || useCuratedRepository)`).
pub fn separator_present(use_official: bool, use_curated: bool) -> bool {
    use_official || use_curated
}

/// The old UI's row search: case-insensitive substring match over the
/// repository id, URL and display name.
///
/// Deviation (logged): the old UI also matched the row's React list key
/// (`repo.listId`, a `crypto.randomUUID()`), which leaks an internal key
/// into the search semantics; the port has no such key and the match is
/// skipped.
pub fn search_matches(id: &str, url: Option<&str>, display_name: &str, query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    let query = query.to_lowercase();
    id.to_lowercase().contains(&query)
        || url
            .map(|url| url.to_lowercase().contains(&query))
            .unwrap_or(false)
        || display_name.to_lowercase().contains(&query)
}

/// The indices of the user repositories the search shows, in load order
/// (the old table's per-row `return null` filter).
pub fn visible_user_repos(repos: &[TauriUserRepository], query: &str) -> Vec<usize> {
    (0..repos.len())
        .filter(|index| {
            let repo = &repos[*index];
            search_matches(&repo.id, repo.url.as_deref(), &repo.display_name, query)
        })
        .collect()
}

/// The reorder payload the old `reorderMutation` sends: after
/// dnd-kit's `arrayMove` on the displayed order, every list id maps back
/// to its repository's `{index, id}` pair in the new display order.
///
/// `from`/`to` are positions in the full displayed order (the old
/// `orderedListIds.indexOf`), not the filtered rows' positions.
pub fn reorder_refs(
    ordered: &[TauriUserRepository],
    from: usize,
    to: usize,
) -> Vec<alcom_core::operations::packages::TauriUserRepositoryRef> {
    use crate::widgets::reorder::array_move;
    let mut order: Vec<usize> = (0..ordered.len()).collect();
    array_move(&mut order, from, to);
    order
        .iter()
        .map(
            |index| alcom_core::operations::packages::TauriUserRepositoryRef {
                index: ordered[*index].index,
                id: ordered[*index].id.clone(),
            },
        )
        .collect()
}

/// The command a visibility toggle issues: the old
/// `setHideRepository` mutation's `shown` branch — checking the box shows
/// the repository, unchecking hides it.
///
/// The old mutation's optimistic cache update inverts the hidden list
/// (`shown` adds the id, `!shown` removes it), which is a no-op for every
/// reachable click: the checkbox state derives from the hidden list, so a
/// click only ever fires in the consistent state. The port issues the
/// command and re-reads the list; the observable result is identical.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VisibilityCommand {
    /// `environmentShowRepository`.
    Show,
    /// `environmentHideRepository`.
    Hide,
}

/// Maps the old checkbox's `onCheckedChange` value to the command.
pub fn visibility_command(checked: bool) -> VisibilityCommand {
    if checked {
        VisibilityCommand::Show
    } else {
        VisibilityCommand::Hide
    }
}

/// One header row of the add-repository dialog's collapsible table (the
/// old `ReorderableList`'s name/value pair).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HeaderRow {
    /// The header name field's raw value.
    pub name: String,
    /// The header value field's raw value.
    pub value: String,
}

/// The add-repository dialog's header validation flags (the old
/// `foundHeaderNameError` / `foundHeaderValueError` / `foundDuplicateHeader`
/// cascade).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HeaderValidation {
    /// At least one row's trimmed name is not an RFC 9110 token.
    pub invalid_names: bool,
    /// At least one row's trimmed value contains a control character.
    pub invalid_values: bool,
    /// Two rows share a trimmed name.
    pub duplicate_names: bool,
}

impl HeaderValidation {
    /// Whether the dialog's Add button is disabled (the old `hasError`
    /// without the URL part).
    pub fn any_header_error(&self) -> bool {
        self.invalid_names || self.invalid_values || self.duplicate_names
    }
}

/// Whether a trimmed header name is an RFC 9110 §5.6.2 token:
/// `[!#$%&'*+\-.^_`|~0-9a-zA-Z]+`.
fn is_token(name: &str) -> bool {
    !name.is_empty()
        && name.chars().all(|ch| {
            ch.is_ascii_alphanumeric()
                || matches!(
                    ch,
                    '!' | '#'
                        | '$'
                        | '%'
                        | '&'
                        | '\''
                        | '*'
                        | '+'
                        | '-'
                        | '.'
                        | '^'
                        | '_'
                        | '`'
                        | '|'
                        | '~'
                )
        })
}

/// Whether a trimmed header value is an RFC 9110 field-value (the old
/// regex `^[\t\x20-\x7E\u0080-\uFFFF]*$`): every character other than
/// ASCII control characters except TAB. JS matches the astral characters
/// as two in-range code units, so the char-wise rule is equivalent.
fn is_field_value(value: &str) -> bool {
    value
        .chars()
        .all(|ch| ch == '\t' || ('\x20'..='\x7E').contains(&ch) || ch > '\x7E')
}

/// The old dialog's per-row validation cascade: rows with both fields
/// empty are skipped entirely; the name is validated as a token and
/// collected for the duplicate check; the value is validated as a
/// field-value.
pub fn validate_headers(rows: &[HeaderRow]) -> HeaderValidation {
    let mut validation = HeaderValidation::default();
    let mut seen: Vec<&str> = Vec::with_capacity(rows.len());
    for row in rows {
        let name = row.name.trim();
        let value = row.value.trim();
        if name.is_empty() && value.is_empty() {
            continue;
        }
        if !is_token(name) {
            validation.invalid_names = true;
        }
        if seen.contains(&name) {
            validation.duplicate_names = true;
        }
        seen.push(name);
        if !is_field_value(value) {
            validation.invalid_values = true;
        }
    }
    validation
}

/// The header map the dialog sends on add: rows with an empty trimmed
/// name are skipped; name and value are trimmed (the old
/// `onAddRepository`).
pub fn headers_map(rows: &[HeaderRow]) -> IndexMap<Box<str>, Box<str>> {
    let mut headers = IndexMap::new();
    for row in rows {
        let name = row.name.trim();
        if name.is_empty() {
            continue;
        }
        headers.insert(name.into(), row.value.trim().into());
    }
    headers
}

/// Whether the URL field blocks the Add button (the old
/// `url.trim() === ""`).
pub fn url_invalid(url: &str) -> bool {
    url.trim().is_empty()
}

/// What the add-repository dialog does with a download outcome (the old
/// `addRepositoryImpl`'s `switch`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AddRepositoryStep {
    /// A thrown-free toast: the locale key and its interpolation values.
    Toast {
        /// The locale key.
        key: &'static str,
        /// The key's interpolation values (`message` for the load failure).
        values: Vec<(&'static str, String)>,
    },
    /// The already-added dialog: the reason and the duplicated repository's
    /// name.
    Duplicated {
        /// Why the repository is duplicated.
        reason: TauriDuplicatedReason,
        /// The duplicated repository's id or URL.
        duplicated_name: String,
    },
    /// The confirming dialog for the downloaded repository.
    Confirming,
}

/// The locale key of the already-added dialog's message (the old
/// `Duplicated`'s `switch`).
pub fn duplicated_message_key(reason: &TauriDuplicatedReason) -> &'static str {
    match reason {
        TauriDuplicatedReason::URLDuplicated => "vpm repositories:dialog:url duplicated",
        TauriDuplicatedReason::IDDuplicated => "vpm repositories:dialog:id duplicated",
    }
}

/// The localized display name of a duplicated repository: the two built-in
/// ids render their localized source names, everything else renders the raw
/// name (the old `duplicatedDisplayName`).
pub fn duplicated_display_name(duplicated_name: &str) -> Option<&'static str> {
    match duplicated_name {
        CURATED_REPO_ID => Some(CURATED_NAME_KEY),
        OFFICIAL_REPO_ID => Some(OFFICIAL_NAME_KEY),
        _ => None,
    }
}

/// Maps a download outcome to the dialog step.
pub fn add_repository_step(info: &TauriDownloadRepository) -> AddRepositoryStep {
    match info {
        TauriDownloadRepository::BadUrl => AddRepositoryStep::Toast {
            key: "vpm repositories:toast:invalid url",
            values: Vec::new(),
        },
        TauriDownloadRepository::DownloadError { message } => AddRepositoryStep::Toast {
            key: "vpm repositories:toast:load failed",
            values: vec![("message", message.clone())],
        },
        TauriDownloadRepository::Duplicated {
            reason,
            duplicated_name,
        } => AddRepositoryStep::Duplicated {
            reason: reason.clone(),
            duplicated_name: duplicated_name.clone(),
        },
        TauriDownloadRepository::Success { .. } => AddRepositoryStep::Confirming,
    }
}

/// One entry of the import flow's repository-list confirmation dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RepositoryListEntry {
    /// A header-less repository: the URL renders as-is.
    Url(String),
    /// A repository with headers: the old
    /// `tc("vpm repositories:dialog:repository with headers", {repoUrl})`.
    WithHeaders(String),
}

/// The list entry for one parsed repository descriptor (the old
/// `shortRepositoryDescription`).
pub fn repository_list_entry(repo: &TauriRepositoryDescriptor) -> RepositoryListEntry {
    if repo.headers.is_empty() {
        RepositoryListEntry::Url(repo.url.to_string())
    } else {
        RepositoryListEntry::WithHeaders(repo.url.to_string())
    }
}

/// The descriptors the import's package confirmation adds: the downloads
/// that succeeded, in the confirmed order (the old `ConfirmingPackages`'s
/// `add`).
pub fn import_add_selection(
    pairs: &[(TauriRepositoryDescriptor, TauriDownloadRepository)],
) -> Vec<TauriRepositoryDescriptor> {
    pairs
        .iter()
        .filter(|(_, download)| matches!(download, TauriDownloadRepository::Success { .. }))
        .map(|(repo, _)| repo.clone())
        .collect()
}

/// The import download dialog's progress labels' keys.
pub const IMPORT_DOWNLOADING_KEY: &str = "vpm repositories:dialog:downloading repositories...";
/// The import download dialog's `Downloaded {{downloaded}}/{{totalCount}}`.
pub const IMPORT_PROGRESS_KEY: &str = "vpm repositories:dialog:downloaded n/m";

#[cfg(test)]
mod tests {
    use super::*;
    use alcom_core::operations::packages::TauriUserRepository;

    fn repo(index: usize, id: &str, url: Option<&str>, display_name: &str) -> TauriUserRepository {
        TauriUserRepository {
            index,
            id: id.to_string(),
            url: url.map(str::to_string),
            display_name: display_name.to_string(),
        }
    }

    #[test]
    fn builtin_rows_follow_the_setting_gates() {
        assert_eq!(
            builtin_repositories(true, true),
            vec![
                BuiltinRepository {
                    repo_id: OFFICIAL_REPO_ID,
                    url: OFFICIAL_REPO_URL,
                    name_key: OFFICIAL_NAME_KEY
                },
                BuiltinRepository {
                    repo_id: CURATED_REPO_ID,
                    url: CURATED_REPO_URL,
                    name_key: CURATED_NAME_KEY
                },
            ]
        );
        assert_eq!(builtin_repositories(true, false).len(), 1);
        assert_eq!(builtin_repositories(false, true).len(), 1);
        assert!(builtin_repositories(false, false).is_empty());
        assert!(separator_present(true, false));
        assert!(separator_present(false, true));
        assert!(!separator_present(false, false));
    }

    #[test]
    fn search_matches_id_url_and_name_case_insensitively() {
        let repos = vec![
            repo(
                0,
                "com.vrchat.base",
                Some("https://vrcget.vrchat.com/base"),
                "VRChat Base",
            ),
            repo(
                1,
                "anatawa12",
                Some("https://vpm.anatawa12.com/vpm.json"),
                "a12",
            ),
        ];
        // empty query shows everything
        assert_eq!(visible_user_repos(&repos, ""), vec![0, 1]);
        // id, url and name all match case-insensitively
        assert_eq!(visible_user_repos(&repos, "VRCGET"), vec![0]);
        assert_eq!(visible_user_repos(&repos, "anatawa"), vec![1]);
        assert_eq!(visible_user_repos(&repos, "base"), vec![0]);
        assert_eq!(visible_user_repos(&repos, "A12"), vec![1]);
        // a URL-less repository still matches on id and name
        let url_less = vec![repo(0, "local", None, "Local Repo")];
        assert_eq!(visible_user_repos(&url_less, "local"), vec![0]);
        assert_eq!(visible_user_repos(&url_less, "repo"), vec![0]);
        assert!(visible_user_repos(&url_less, "https").is_empty());
        // no match
        assert!(visible_user_repos(&repos, "zzz").is_empty());
    }

    #[test]
    fn reorder_maps_the_moved_order_to_index_id_pairs() {
        let ordered = vec![
            repo(0, "a", Some("https://a.example"), "A"),
            repo(1, "b", Some("https://b.example"), "B"),
            repo(2, "c", Some("https://c.example"), "C"),
            repo(3, "d", Some("https://d.example"), "D"),
        ];
        // dnd-kit arrayMove([0,1,2,3], 0, 2) == [1,2,0,3]
        let refs = reorder_refs(&ordered, 0, 2);
        assert_eq!(
            refs.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(),
            vec!["b", "c", "a", "d"]
        );
        assert_eq!(
            refs.iter().map(|x| x.index).collect::<Vec<_>>(),
            vec![1, 2, 0, 3]
        );
        // arrayMove([0,1,2,3], 3, 1) == [0,3,1,2]
        let refs = reorder_refs(&ordered, 3, 1);
        assert_eq!(
            refs.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(),
            vec!["a", "d", "b", "c"]
        );
        // a same-position drop is a no-op reorder
        let refs = reorder_refs(&ordered, 2, 2);
        assert_eq!(
            refs.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(),
            vec!["a", "b", "c", "d"]
        );
    }

    #[test]
    fn visibility_toggle_maps_the_checkbox_to_the_command() {
        assert_eq!(visibility_command(true), VisibilityCommand::Show);
        assert_eq!(visibility_command(false), VisibilityCommand::Hide);
    }

    #[test]
    fn header_validation_pins_the_old_cascade() {
        // both-empty rows are skipped entirely
        assert!(!validate_headers(&[HeaderRow::default()]).any_header_error());
        // valid token + value
        assert!(
            !validate_headers(&[HeaderRow {
                name: " X-Token ".into(),
                value: " value ".into(),
            }])
            .any_header_error()
        );
        // a space in the name is not a token
        assert!(
            validate_headers(&[HeaderRow {
                name: "X Token".into(),
                value: "".into(),
            }])
            .invalid_names
        );
        // an empty name with a value is an invalid name
        assert!(
            validate_headers(&[HeaderRow {
                name: "".into(),
                value: "v".into(),
            }])
            .invalid_names
        );
        // duplicate trimmed names
        assert!(
            validate_headers(&[
                HeaderRow {
                    name: "A".into(),
                    value: "".into()
                },
                HeaderRow {
                    name: " A ".into(),
                    value: "".into()
                },
            ])
            .duplicate_names
        );
        // control characters in the value are invalid; tab is fine
        assert!(
            validate_headers(&[HeaderRow {
                name: "A".into(),
                value: "a\u{7}b".into(),
            }])
            .invalid_values
        );
        assert!(
            !validate_headers(&[HeaderRow {
                name: "A".into(),
                value: "a\tb".into(),
            }])
            .invalid_values
        );
        // non-ascii values are fine (the old regex's \u0080-\uFFFF range)
        assert!(
            !validate_headers(&[HeaderRow {
                name: "A".into(),
                value: "あ\u{1F600}".into(),
            }])
            .invalid_values
        );
    }

    #[test]
    fn headers_map_skips_empty_names_and_trims() {
        let headers = headers_map(&[
            HeaderRow::default(),
            HeaderRow {
                name: " A ".into(),
                value: " v ".into(),
            },
            HeaderRow {
                name: "   ".into(),
                value: "dropped".into(),
            },
            HeaderRow {
                name: "B".into(),
                value: "".into(),
            },
        ]);
        assert_eq!(headers.len(), 2);
        assert_eq!(&**headers.get("A").unwrap(), "v");
        assert_eq!(&**headers.get("B").unwrap(), "");
    }

    #[test]
    fn url_validity_requires_a_trimmed_url() {
        assert!(url_invalid(""));
        assert!(url_invalid("   "));
        assert!(!url_invalid(" https://x.example "));
    }

    #[test]
    fn download_outcomes_map_to_the_dialog_steps() {
        assert_eq!(
            add_repository_step(&TauriDownloadRepository::BadUrl),
            AddRepositoryStep::Toast {
                key: "vpm repositories:toast:invalid url",
                values: vec![]
            }
        );
        match add_repository_step(&TauriDownloadRepository::DownloadError {
            message: "boom".into(),
        }) {
            AddRepositoryStep::Toast { key, values } => {
                assert_eq!(key, "vpm repositories:toast:load failed");
                assert_eq!(values, vec![("message", "boom".to_string())]);
            }
            other => panic!("unexpected step {other:?}"),
        }
        match add_repository_step(&TauriDownloadRepository::Duplicated {
            reason: TauriDuplicatedReason::IDDuplicated,
            duplicated_name: CURATED_REPO_ID.into(),
        }) {
            AddRepositoryStep::Duplicated {
                reason,
                duplicated_name,
            } => {
                assert_eq!(reason, TauriDuplicatedReason::IDDuplicated);
                assert_eq!(duplicated_name, CURATED_REPO_ID);
            }
            other => panic!("unexpected step {other:?}"),
        }
        assert_eq!(
            add_repository_step(&TauriDownloadRepository::Success {
                value: alcom_core::operations::packages::TauriRemoteRepositoryInfo {
                    display_name: "X".into(),
                    id: "x".into(),
                    url: "https://x.example".into(),
                    packages: vec![],
                }
            }),
            AddRepositoryStep::Confirming
        );
        assert_eq!(
            duplicated_message_key(&TauriDuplicatedReason::URLDuplicated),
            "vpm repositories:dialog:url duplicated"
        );
        assert_eq!(
            duplicated_message_key(&TauriDuplicatedReason::IDDuplicated),
            "vpm repositories:dialog:id duplicated"
        );
        assert_eq!(
            duplicated_display_name(CURATED_REPO_ID),
            Some(CURATED_NAME_KEY)
        );
        assert_eq!(
            duplicated_display_name(OFFICIAL_REPO_ID),
            Some(OFFICIAL_NAME_KEY)
        );
        assert_eq!(duplicated_display_name("other"), None);
    }

    #[test]
    fn import_entries_and_add_selection_follow_the_old_flow() {
        let plain = TauriRepositoryDescriptor {
            url: "https://a.example".parse().unwrap(),
            headers: IndexMap::new(),
        };
        let with_headers = TauriRepositoryDescriptor {
            url: "https://b.example".parse().unwrap(),
            headers: [("A".into(), "1".into())].into(),
        };
        assert_eq!(
            repository_list_entry(&plain),
            RepositoryListEntry::Url("https://a.example/".into())
        );
        assert_eq!(
            repository_list_entry(&with_headers),
            RepositoryListEntry::WithHeaders("https://b.example/".into())
        );

        let ok = TauriDownloadRepository::Success {
            value: alcom_core::operations::packages::TauriRemoteRepositoryInfo {
                display_name: "X".into(),
                id: "x".into(),
                url: "https://x.example".into(),
                packages: vec![],
            },
        };
        let pairs = vec![
            (
                plain.clone(),
                TauriDownloadRepository::DownloadError {
                    message: "e".into(),
                },
            ),
            (with_headers.clone(), ok.clone()),
            (plain.clone(), ok),
        ];
        let selection = import_add_selection(&pairs);
        assert_eq!(selection.len(), 2);
        assert_eq!(selection[0].url, with_headers.url);
        assert_eq!(selection[1].url, plain.url);
    }
}
