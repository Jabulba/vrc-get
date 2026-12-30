/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! The application updater shares a versioned install slot and the core's
//! verified download path between the workspace and the classic parity view.
//!
//! The native window owns foreground checks, dismissal, progress, errors and
//! restart confirmation. It stages a result only while the check is active.
//! Transport errors can retry the same version. Other failures require a
//! fresh confirmation. Background checks are silent and leave the slot alone.
//!
//! The public service commands and classic view retain the shipping GUI's
//! status, release note, progress and error mapping for parity callers.

pub mod service;
pub mod view;

use alcom_core::updater::UpdaterStatus;
use indexmap::IndexMap;

pub use service::{
    BACKGROUND_CHECK_INTERVAL, CheckOutcome, InstallError, InstallFailure, UpdaterService,
    run_background_checks, surface_install_failure,
};

/// The ALCOM website the "Open Download Page" button opens
/// (`CheckForUpdateMessage.tsx`: `utilOpenUrl("https://an12.net/alcom/")`).
pub const ALCOM_WEBSITE_URL: &str = "https://an12.net/alcom/";

/// The changelog placeholder when the release provides no notes. The
/// shipping GUI hardcodes this English literal (it is not an i18n key);
/// parity keeps it verbatim.
pub const NO_DESCRIPTION_PROVIDED: &str = "no description is provided";

/// The user-visible error text every updater failure surfaces as: the
/// shipping GUI's `From<updater::Error> for RustError` conversion masks the
/// detail behind this string (logging it with `gui_toast = false`) and the
/// log-toast mechanism toasts it.
pub const FAILED_TO_LOAD_LATEST_RELEASE: &str = "failed to load the latest release";

/// The user-visible error text when the install slot no longer holds the
/// update the dialog was opened for (`util_install_and_upgrade`).
pub const UPDATE_DATA_VERSION_MISMATCH: &str = "Update data version mismatch";

/// The user-visible error text when the install slot is empty.
pub const NO_UPDATE_RESPONSE: &str = "No update response found";

/// The i18n keys of the updater UX. Every key exists in the nine shipped
/// locale files (byte-locked; the keys are reused verbatim, none added).
pub mod keys {
    /// `check update:toast:no updates` — the manual check's up-to-date toast.
    pub const NO_UPDATES: &str = "check update:toast:no updates";
    /// `check update:dialog:title` — the dialog title ("ALCOM Updates").
    pub const DIALOG_TITLE: &str = "check update:dialog:title";
    /// `check update:dialog:new version description` — Updatable status.
    pub const STATUS_UPDATABLE: &str = "check update:dialog:new version description";
    /// `check update:dialog:new version no platform description` — NoPlatform.
    pub const STATUS_NO_PLATFORM: &str = "check update:dialog:new version no platform description";
    /// `check update:dialog:new version not updatable description` — NotUpdatable.
    pub const STATUS_NOT_UPDATABLE: &str =
        "check update:dialog:new version not updatable description";
    /// `check update:dialog:new version updater disabled base description`.
    pub const STATUS_UPDATER_DISABLED_BASE: &str =
        "check update:dialog:new version updater disabled base description";
    /// `check update:dialog:new version updater how to upgrade fallback` —
    /// the fallback of the externally localized disabled message.
    pub const UPDATER_DISABLED_FALLBACK: &str =
        "check update:dialog:new version updater how to upgrade fallback";
    /// `check update:dialog:current version` (the key carries the colon).
    pub const CURRENT_VERSION: &str = "check update:dialog:current version";
    /// `check update:dialog:latest version` (the key carries the colon).
    pub const LATEST_VERSION: &str = "check update:dialog:latest version";
    /// `check update:dialog:changelog`.
    pub const CHANGELOG: &str = "check update:dialog:changelog";
    /// `check update:dialog:dismiss`.
    pub const DISMISS: &str = "check update:dialog:dismiss";
    /// `check update:dialog:open download page`.
    pub const OPEN_DOWNLOAD_PAGE: &str = "check update:dialog:open download page";
    /// `check update:dialog:update` ("Download & Update!").
    pub const UPDATE: &str = "check update:dialog:update";
    /// `check update:dialog:downloading...`.
    pub const DOWNLOADING: &str = "check update:dialog:downloading...";
    /// `check update:dialog:relaunching...`.
    pub const RELAUNCHING: &str = "check update:dialog:relaunching...";
}

/// The update the check found, in the shape the dialog consumes: the
/// shipping GUI's `CheckForUpdateResponse` fields.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AvailableUpdate {
    /// The installed version (`current_version` in the response).
    pub current_version: String,
    /// The available version (`latest_version` in the response).
    pub latest_version: String,
    /// What the installation allows: drives the status message and buttons.
    pub status: UpdaterStatus,
    /// The release notes (`update_description` in the response).
    pub release_notes: Option<String>,
    /// The packager-provided per-locale upgrade hints shown for
    /// [`UpdaterStatus::UpdaterDisabled`] (`updater_disabled_messages`).
    pub updater_disabled_messages: Option<IndexMap<String, String>>,
    /// The [`alcom_core::state::UpdaterState`] slot version; the install
    /// refuses to run unless it still matches (stale-dialog guard).
    pub slot_version: u32,
}

impl AvailableUpdate {
    /// Builds the dialog payload from a core [`alcom_core::updater::Update`]
    /// stored in the slot under `slot_version`.
    pub fn from_update(update: alcom_core::updater::Update, slot_version: u32) -> Self {
        Self {
            current_version: update.current_version,
            latest_version: update.version,
            status: update.updater_status,
            release_notes: update.body,
            updater_disabled_messages: updater_disabled_messages(),
            slot_version,
        }
    }
}

/// The shipping GUI's status-message mapping
/// (`CheckForUpdateMessage.tsx`'s `switch (response.updater_status)`).
pub fn status_message_key(status: UpdaterStatus) -> &'static str {
    match status {
        UpdaterStatus::Updatable => keys::STATUS_UPDATABLE,
        UpdaterStatus::NoPlatform => keys::STATUS_NO_PLATFORM,
        UpdaterStatus::NotUpdatable => keys::STATUS_NOT_UPDATABLE,
        UpdaterStatus::UpdaterDisabled => keys::STATUS_UPDATER_DISABLED_BASE,
    }
}

/// `withDownloadButton`: only an Updatable installation can self-update.
pub fn shows_download_button(status: UpdaterStatus) -> bool {
    matches!(status, UpdaterStatus::Updatable)
}

/// `withDownloadLink`: inform-only statuses point at the download page;
/// UpdaterDisabled points at the package manager instead.
pub fn shows_download_link(status: UpdaterStatus) -> bool {
    !matches!(
        status,
        UpdaterStatus::Updatable | UpdaterStatus::UpdaterDisabled
    )
}

/// The packager-provided disabled-update messages: the shipping GUI reads
/// `ALCOM_UPDATER_DISABLED_MESSAGE` at build time under its
/// `no-self-updater` packaging (`commands/util.rs`). The env is only set on
/// those package-manager builds, so ordinary builds — including this crate,
/// which has no such feature — compile the read to `None`.
fn updater_disabled_messages() -> Option<IndexMap<String, String>> {
    option_env!("ALCOM_UPDATER_DISABLED_MESSAGE").and_then(|x| serde_json::from_str(x).ok())
}

/// The externally localized upgrade hint for [`UpdaterStatus::UpdaterDisabled`].
///
/// Shipping GUI semantics (`lib/i18n.ts` `localizeExternalImpl` +
/// `localizeExternalComponent`): the first locale of the i18next fallback
/// chain (`[current, en]`) present in the map wins; the message renders as
/// rich text (the `<Trans>` allowance); when the map has no entry, the
/// fallback key's translation shows instead.
pub fn localize_disabled_message(
    messages: &Option<IndexMap<String, String>>,
    language: crate::i18n::Language,
) -> Option<String> {
    let messages = messages.as_ref()?;
    for code in [language.code(), "en"] {
        if let Some(message) = messages.get(code) {
            return Some(message.clone());
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Download progress
// ---------------------------------------------------------------------------

/// The dialog's downloading state (`ConfirmStatus`'s `downloading` variant).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DownloadProgressState {
    /// Bytes downloaded so far (capped at the estimate when the total is
    /// unknown).
    pub downloaded: usize,
    /// The denominator the progress bar shows (`value / max`).
    pub total: u64,
    /// The classic bar caps unknown-length transfers at a platform estimate.
    /// Keep the actual count for the native indeterminate bar and byte label.
    pub received_without_length: Option<usize>,
}

impl DownloadProgressState {
    /// The state right after the user pressed "Download & Update!"
    /// (shipping GUI: `{ state: "downloading", downloaded: 0, total: 100 }`
    /// — the placeholder total until the first progress event).
    pub fn initial() -> Self {
        Self {
            downloaded: 0,
            total: 100,
            received_without_length: Some(0),
        }
    }

    /// Folds one `DownloadProgress` event in, mirroring the shipping GUI's
    /// reducer:
    ///
    /// - a known total (the `Content-Length` header): the counter accumulates
    ///   the received chunks and the denominator becomes the announced total;
    /// - no total: the denominator is the per-OS estimate and the counter is
    ///   capped at it ("this data is based on previous releases").
    pub fn apply_progress(&self, received: usize, total: Option<u64>) -> Self {
        let bytes = self
            .received_without_length
            .unwrap_or(self.downloaded)
            .saturating_add(received);
        match total.filter(|&length| length > 0) {
            Some(total) => Self {
                downloaded: bytes,
                total,
                received_without_length: None,
            },
            None => {
                let estimate = estimated_total_size();
                Self {
                    downloaded: bytes.min(estimate as usize),
                    total: estimate,
                    received_without_length: Some(bytes),
                }
            }
        }
    }
}

/// The per-OS estimated payload size the shipping GUI falls back to when the
/// download announces no `Content-Length` ("this data is based on previous
/// releases", keyed by `globalInfo.osType`).
pub fn estimated_total_size() -> u64 {
    if cfg!(target_os = "windows") {
        6 * 1000 * 1000
    } else if cfg!(target_os = "macos") {
        20 * 1000 * 1000
    } else {
        90 * 1000 * 1000
    }
}

// ---------------------------------------------------------------------------
// Update flow state (dialog lifecycle)
// ---------------------------------------------------------------------------

/// Only transport failures can retry the same download. Installation and
/// verification failures require a fresh review.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallProblem {
    Interrupted,
    Verification,
    Installation,
    Expired,
}

/// Dialog state shared by the update command and the native window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateFlow {
    Idle,
    Checking,
    UpToDate,
    CheckFailed,
    Complete,
    Confirming(AvailableUpdate),
    InstallFailed {
        update: AvailableUpdate,
        problem: InstallProblem,
    },
    Installing {
        update: AvailableUpdate,
    },
    Downloading {
        update: AvailableUpdate,
        progress: DownloadProgressState,
    },
    Relaunching {
        update: AvailableUpdate,
    },
}

impl UpdateFlow {
    /// Opens the dialog for a check result (shipping GUI: the dialog opens
    /// with the confirming status).
    pub fn open(update: AvailableUpdate) -> Self {
        Self::Confirming(update)
    }

    /// "Download & Update!" pressed: the confirming state starts the
    /// download (shipping GUI: `{ state: "downloading", downloaded: 0,
    /// total: 100 }`). Only the confirming state can start a download.
    pub fn start_download(self) -> Option<Self> {
        match self {
            Self::Confirming(update) if shows_download_button(update.status) => {
                Some(Self::Downloading {
                    update,
                    progress: DownloadProgressState::initial(),
                })
            }
            _ => None,
        }
    }

    /// Folds a download-progress event in; events outside the downloading
    /// state are ignored (the old UI's reducer returns the state unchanged).
    pub fn apply_progress(&mut self, received: usize, total: Option<u64>) {
        if let Self::Downloading { progress, .. } = self {
            *progress = progress.apply_progress(received, total);
        }
    }

    /// The core emits DownloadComplete after verification, before calling
    /// the platform installer. A later install error must still be visible.
    pub fn mark_downloaded(&mut self) {
        if let Self::Downloading { update, .. } = self {
            *self = Self::Installing {
                update: update.clone(),
            };
        }
    }

    pub fn locked(&self) -> bool {
        matches!(
            self,
            Self::Downloading { .. } | Self::Installing { .. } | Self::Relaunching { .. }
        )
    }

    /// The install procedure finished: the dialog switches to the relaunch
    /// state (`waitingForRelaunch`) and the host restarts the app right
    /// after (shipping GUI: `app_handle.restart()` after install).
    pub fn mark_installed(&mut self) {
        if let Self::Downloading { update, .. } | Self::Installing { update } = self {
            *self = Self::Relaunching {
                update: update.clone(),
            };
        }
    }

    /// Closes the dialog (Dismiss, or a check that found nothing).
    pub fn close(&mut self) {
        *self = Self::Idle;
    }

    /// The update the flow carries, if any (Confirming and beyond).
    pub fn update(&self) -> Option<&AvailableUpdate> {
        match self {
            Self::Idle | Self::Checking | Self::UpToDate | Self::CheckFailed | Self::Complete => {
                None
            }
            Self::Confirming(update)
            | Self::Installing { update }
            | Self::InstallFailed { update, .. }
            | Self::Downloading { update, .. }
            | Self::Relaunching { update, .. } => Some(update),
        }
    }

    /// The progress state while downloading.
    pub fn progress(&self) -> Option<&DownloadProgressState> {
        match self {
            Self::Downloading { progress, .. } => Some(progress),
            _ => None,
        }
    }

    /// Whether the dialog shows the relaunch message.
    pub fn is_relaunching(&self) -> bool {
        matches!(self, Self::Relaunching { .. })
    }
}

// ---------------------------------------------------------------------------
// Release notes rendering (LinkedText parity)
// ---------------------------------------------------------------------------

/// One segment of release notes: literal text, or a URL the shipping GUI
/// renders as an [`ExternalLink`](the old UI's underlined, system-browser
/// opening link).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoteSegment {
    Text(String),
    Link(String),
}

/// Splits release notes the way the shipping GUI's `LinkedText` does: every
/// `https://` URL of the shape its regex matches becomes a link, the rest
/// stays literal text, and line breaks survive (`whitespace-pre-wrap`).
///
/// The shipping regex
/// (`/https:\/\/[a-zA-Z0-9]+(?:\.[a-zA-Z0-9]+)+\/[a-zA-Z0-9$\-_.+!*'()%/?#]*/g`)
/// requires a dotted domain followed by `/`; the scanner below reproduces its
/// matching exactly, including the backtracking cases (a trailing dot before
/// the slash kills the match, and matching resumes after each match's end).
pub fn split_release_notes(text: &str) -> Vec<NoteSegment> {
    const SCHEME: &str = "https://";
    let bytes = text.as_bytes();
    let mut segments = Vec::new();
    let mut last = 0;
    let mut cursor = 0;
    while cursor < bytes.len() {
        if !bytes[cursor..].starts_with(SCHEME.as_bytes()) {
            cursor += 1;
            continue;
        }
        let Some((_, path_end)) = url_span(text, cursor + SCHEME.len()) else {
            cursor += 1;
            continue;
        };
        push_text(&mut segments, &text[last..cursor]);
        segments.push(NoteSegment::Link(text[cursor..path_end].to_string()));
        cursor = path_end;
        last = path_end;
    }
    push_text(&mut segments, &text[last..]);
    segments
}

/// Appends a non-empty text segment (empty strings render as nothing).
fn push_text(segments: &mut Vec<NoteSegment>, text: &str) {
    if !text.is_empty() {
        segments.push(NoteSegment::Text(text.to_string()));
    }
}

/// The end offsets of the URL starting at `start` (just after `https://`):
/// `(domain_end, path_end)`, where the URL spans `start - 8 .. path_end`.
///
/// Mirrors the shipping regex's matching: the maximal `[a-zA-Z0-9.]+` run is
/// the domain candidate — valid only when it holds at least one dot, does not
/// start or end with a dot, and holds no empty label (`..`) — and the `/`
/// that must follow it opens the path run
/// `[a-zA-Z0-9$\-_.+!*'()%/?#]*`.
fn url_span(text: &str, start: usize) -> Option<(usize, usize)> {
    let bytes = text.as_bytes();
    let mut domain_end = start;
    while domain_end < bytes.len() && is_domain_char(bytes[domain_end]) {
        domain_end += 1;
    }
    let domain = &text[start..domain_end];
    if !is_valid_domain(domain) {
        return None;
    }
    if bytes.get(domain_end) != Some(&b'/') {
        return None;
    }
    let mut path_end = domain_end + 1;
    while path_end < bytes.len() && is_path_char(bytes[path_end]) {
        path_end += 1;
    }
    Some((domain_end, path_end))
}

fn is_valid_domain(domain: &str) -> bool {
    !domain.is_empty()
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && !domain.contains("..")
}

fn is_domain_char(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'.'
}

fn is_path_char(byte: u8) -> bool {
    byte.is_ascii_alphanumeric()
        || matches!(
            byte,
            b'$' | b'-'
                | b'_'
                | b'.'
                | b'+'
                | b'!'
                | b'*'
                | b'\''
                | b'('
                | b')'
                | b'%'
                | b'/'
                | b'?'
                | b'#'
        )
}

// ---------------------------------------------------------------------------
// Contract tests (the pure layer: no I/O, no gpui window)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_message_and_button_mapping_matches_old_ui() {
        // CheckForUpdateMessage.tsx: message per status, Dismiss always,
        // Update iff Updatable, download page iff neither of the other two.
        assert_eq!(
            status_message_key(UpdaterStatus::Updatable),
            "check update:dialog:new version description"
        );
        assert_eq!(
            status_message_key(UpdaterStatus::NoPlatform),
            "check update:dialog:new version no platform description"
        );
        assert_eq!(
            status_message_key(UpdaterStatus::NotUpdatable),
            "check update:dialog:new version not updatable description"
        );
        assert_eq!(
            status_message_key(UpdaterStatus::UpdaterDisabled),
            "check update:dialog:new version updater disabled base description"
        );

        assert!(shows_download_button(UpdaterStatus::Updatable));
        assert!(!shows_download_button(UpdaterStatus::NoPlatform));
        assert!(!shows_download_button(UpdaterStatus::NotUpdatable));
        assert!(!shows_download_button(UpdaterStatus::UpdaterDisabled));

        assert!(!shows_download_link(UpdaterStatus::Updatable));
        assert!(shows_download_link(UpdaterStatus::NoPlatform));
        assert!(shows_download_link(UpdaterStatus::NotUpdatable));
        assert!(!shows_download_link(UpdaterStatus::UpdaterDisabled));
    }

    #[test]
    fn progress_reducer_mirrors_the_old_ui() {
        // Known total: accumulate received, denominator = announced total.
        let state = DownloadProgressState::initial();
        assert_eq!((state.downloaded, state.total), (0, 100));
        let state = state.apply_progress(300, Some(1000));
        assert_eq!((state.downloaded, state.total), (300, 1000));
        let state = state.apply_progress(250, Some(1000));
        assert_eq!((state.downloaded, state.total), (550, 1000));

        // Unknown total: per-OS estimate caps the counter.
        let state = DownloadProgressState::initial();
        let estimate = estimated_total_size();
        let state = state.apply_progress((estimate - 1) as usize, None);
        assert_eq!(
            (state.downloaded, state.total),
            ((estimate - 1) as usize, estimate)
        );
        // Overshoot clamps at the estimate (Math.min in the old UI).
        let state = state.apply_progress(1000, None);
        assert_eq!(
            (state.downloaded, state.total),
            (estimate as usize, estimate)
        );
    }

    #[test]
    fn estimated_size_matches_the_old_ui_table() {
        // WindowsNT: 6 MB, Darwin: 20 MB, Linux: 90 MB (check-for-update.ts).
        let expected = if cfg!(target_os = "windows") {
            6_000_000
        } else if cfg!(target_os = "macos") {
            20_000_000
        } else {
            90_000_000
        };
        assert_eq!(estimated_total_size(), expected);
    }

    #[test]
    fn release_notes_splitting_matches_the_old_ui_regex() {
        // The shipping regex: https://d主[alphanumeric]+(\.[...]+)+/path-chars*
        let cases: &[(&str, Vec<NoteSegment>)] = &[
            ("plain text", vec![NoteSegment::Text("plain text".into())]),
            (
                "see https://an12.net/alcom/ for details",
                vec![
                    NoteSegment::Text("see ".into()),
                    NoteSegment::Link("https://an12.net/alcom/".into()),
                    NoteSegment::Text(" for details".into()),
                ],
            ),
            // No path slash: the regex requires `/` after the domain.
            (
                "https://example.com alone",
                vec![NoteSegment::Text("https://example.com alone".into())],
            ),
            // Trailing dot before the slash kills the match (backtracking).
            (
                "https://example.com./x",
                vec![NoteSegment::Text("https://example.com./x".into())],
            ),
            // Empty label kills it.
            (
                "https://a..b/c",
                vec![NoteSegment::Text("https://a..b/c".into())],
            ),
            // Single label (no dot) never matches.
            (
                "https://localhost/x",
                vec![NoteSegment::Text("https://localhost/x".into())],
            ),
            // Full path character class, including query/fragment-ish tails.
            // (`=` is not a path character in the old regex: the match ends
            // there and the rest stays text.)
            (
                "see https://example.com/a-b_c.d?x=1#y$z!*( )%+ -kept",
                vec![
                    NoteSegment::Text("see ".into()),
                    NoteSegment::Link("https://example.com/a-b_c.d?x".into()),
                    NoteSegment::Text("=1#y$z!*( )%+ -kept".into()),
                ],
            ),
            // The single quote is a path character in the old regex.
            (
                "https://a.b/c'd",
                vec![NoteSegment::Link("https://a.b/c'd".into())],
            ),
            // Multiple links: matching resumes after each match's end.
            (
                "https://a.com/1 and https://b.org/2",
                vec![
                    NoteSegment::Link("https://a.com/1".into()),
                    NoteSegment::Text(" and ".into()),
                    NoteSegment::Link("https://b.org/2".into()),
                ],
            ),
            // http:// (not https) never matches.
            (
                "http://example.com/x",
                vec![NoteSegment::Text("http://example.com/x".into())],
            ),
            // Line breaks survive (whitespace-pre-wrap parity).
            (
                "line1\nhttps://example.com/x\nline3",
                vec![
                    NoteSegment::Text("line1\n".into()),
                    NoteSegment::Link("https://example.com/x".into()),
                    NoteSegment::Text("\nline3".into()),
                ],
            ),
            // "https://" prefix embedded in a longer word still matches from
            // the scheme (regex scans every start position).
            (
                "xhttps://a.b/c",
                vec![
                    NoteSegment::Text("x".into()),
                    NoteSegment::Link("https://a.b/c".into()),
                ],
            ),
            // A scheme inside the scheme: the inner one matches.
            (
                "https://https://a.b/c",
                vec![
                    NoteSegment::Text("https://".into()),
                    NoteSegment::Link("https://a.b/c".into()),
                ],
            ),
        ];
        for (text, expected) in cases {
            assert_eq!(&split_release_notes(text), expected, "splitting {text:?}");
        }

        // Round trip: the segments' text concatenates back to the input.
        let tricky = "no url here\nhttps://a.b/c?d=e#f\ngone: https://a.b (paren)\n";
        let joined: String = split_release_notes(tricky)
            .iter()
            .map(|segment| match segment {
                NoteSegment::Text(text) | NoteSegment::Link(text) => text.clone(),
            })
            .collect();
        assert_eq!(joined, tricky);
    }

    #[test]
    fn unicode_notes_keep_links_on_character_boundaries() {
        use NoteSegment::*;
        assert_eq!(
            split_release_notes("更新 🌐 https://one.example/a • https://two.example/b完了"),
            vec![
                Text("更新 🌐 ".into()),
                Link("https://one.example/a".into()),
                Text(" • ".into()),
                Link("https://two.example/b".into()),
                Text("完了".into()),
            ]
        );
    }

    #[test]
    fn disabled_message_localization_follows_the_fallback_chain() {
        let mut messages = IndexMap::new();
        messages.insert("en".to_string(), "english hint".to_string());
        messages.insert("ja".to_string(), "日本語ヒント".to_string());

        use crate::i18n::Language;
        assert_eq!(
            localize_disabled_message(&Some(messages.clone()), Language::Ja).as_deref(),
            Some("日本語ヒント")
        );
        assert_eq!(
            localize_disabled_message(&Some(messages), Language::En).as_deref(),
            Some("english hint")
        );
        // A language missing from the map falls back to English.
        let mut en_only = IndexMap::new();
        en_only.insert("en".to_string(), "english hint".to_string());
        assert_eq!(
            localize_disabled_message(&Some(en_only), Language::Fr).as_deref(),
            Some("english hint")
        );
        // No map (or no entries): the caller shows the fallback key.
        assert_eq!(localize_disabled_message(&None, Language::En), None);
        let empty = IndexMap::new();
        assert_eq!(localize_disabled_message(&Some(empty), Language::En), None);
    }

    #[test]
    fn update_flow_lifecycle_mirrors_the_old_ui_reducer() {
        let update = test_update(UpdaterStatus::Updatable);

        // Idle -> Confirming: the dialog opens with the update.
        let mut flow = UpdateFlow::Idle;
        assert!(flow.update().is_none());
        flow = UpdateFlow::open(update.clone());
        assert!(matches!(flow, UpdateFlow::Confirming(_)));
        assert_eq!(flow.update(), Some(&update));

        // Confirming -> Downloading: the progress starts at 0/100.
        let mut flow = flow.start_download().expect("confirming starts download");
        assert_eq!(flow.progress(), Some(&DownloadProgressState::initial()));

        // Progress events fold into the downloading state.
        flow.apply_progress(500, Some(1000));
        assert_eq!(flow.progress().map(|p| p.downloaded), Some(500));
        flow.apply_progress(200, Some(1000));
        assert_eq!(
            flow.progress().map(|p| (p.downloaded, p.total)),
            Some((700, 1000))
        );

        // Downloading -> Relaunching: the install procedure finished.
        flow.mark_installed();
        assert!(flow.is_relaunching());
        assert!(flow.progress().is_none());
        assert_eq!(flow.update(), Some(&update));

        // Closing returns to Idle.
        flow.close();
        assert!(matches!(flow, UpdateFlow::Idle));

        // Guards mirror the old reducer: states that cannot start a download
        // or finish an install stay unchanged.
        assert!(UpdateFlow::Idle.start_download().is_none());
        let mut idle = UpdateFlow::Idle;
        idle.apply_progress(10, Some(100));
        idle.mark_installed();
        assert!(matches!(idle, UpdateFlow::Idle));

        let mut confirming = UpdateFlow::open(update);
        let before = confirming.clone();
        confirming.mark_installed();
        assert_eq!(confirming, before);
    }

    /// A minimal [`AvailableUpdate`] for the flow tests.
    fn test_update(status: UpdaterStatus) -> AvailableUpdate {
        AvailableUpdate {
            current_version: "1.0.0".to_string(),
            latest_version: "2.0.0".to_string(),
            status,
            release_notes: Some("changelog".to_string()),
            updater_disabled_messages: None,
            slot_version: 1,
        }
    }
}
