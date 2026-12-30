/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! The shared native-picker prompt+parse stage (ticket #059 — #038 Card 7).
//!
//! The five picker flows in the projects view — the settings/setup `pick_path`,
//! the packages `pick_packages`, and the copy / create / add project pickers —
//! each ran the same prompt-and-parse shape: build [`PathPromptOptions`], queue
//! the platform prompt, await the answer, and map the four result shapes onto
//! the flow's handling. This module concentrates that prompt+parse stage into
//! one [picker outcome]: the parsed result of a native pick — cancelled /
//! invalid selection / selected paths / failed — decoupled from what each flow
//! does with it.
//!
//! # Behavior neutrality
//!
//! The consolidation covers **only** the prompt+parse stage; each flow's
//! handling of the outcome lives in the projects view's outcome seams.
//! The five-way failure-toast divergence this module catalogued was
//! #042's parity ticket, since resolved: all five flows now share one
//! policy — a picker failure is logged without a toast (the old UI's
//! dialog plugin folded a platform failure into the no-selection no-op,
//! and its only picker-stage error was unrecoverable, which
//! `toastThrownError` skipped). The pure parse [`parse_picker_outcome`]
//! is extracted with unit tests because this shape had zero coverage
//! before (no goldens, no tests); the extraction is the mitigation.

use std::path::PathBuf;

use gpui::{AsyncApp, PathPromptOptions};

/// The parsed result of a native pick — the [picker outcome], decoupled from
/// what each flow does with it.
///
/// `T` is the flow's selected-path payload: [`PathBuf`] for the flows that pass
/// picks through untouched, `String` for the flows that UTF-8-validate (pick
/// validation) before the core apply.
#[derive(Debug)]
pub(crate) enum PickerOutcome<T> {
    /// The user cancelled the picker, or the picker task dropped its answer
    /// (a cancelled prompt).
    Cancelled,
    /// A selected path failed UTF-8 validation — the invalid selection.
    InvalidSelection,
    /// The selected paths, converted by the flow's parse mode. An empty
    /// selection is `Selected(vec![])`, distinct from [`Cancelled`](PickerOutcome::Cancelled).
    Selected(Vec<T>),
    /// The picker itself failed; carries the error's message.
    Failed(String),
}

/// The raw parse mode: selected paths pass through untouched (no UTF-8
/// validation). Used by the flows that feed raw picks to the screen.
pub(crate) fn keep_paths(paths: Vec<PathBuf>) -> Option<Vec<PathBuf>> {
    Some(paths)
}

/// The UTF-8 parse mode (pick validation): every selected path must be valid
/// UTF-8; the first invalid path invalidates the whole selection (the old add
/// loop breaks on the first invalid path; create's old shape took the first
/// and validated only it — equivalent under the single-selection contract).
/// Returns `None` on an invalid selection.
pub(crate) fn validated_dirs(paths: Vec<PathBuf>) -> Option<Vec<String>> {
    let mut dirs = Vec::with_capacity(paths.len());
    for path in paths {
        match path.into_os_string().into_string() {
            Ok(dir) => dirs.push(dir),
            Err(_) => return None,
        }
    }
    Some(dirs)
}

/// The pure parse: maps the awaited platform result onto a [picker outcome].
///
/// `awaited` is the `prompt_for_paths`/`prompt_for_new_path` receiver's
/// answer — the inner `Result` is the platform's answer (or its error), the
/// outer `Result` is the task's delivery (a dropped sender is a cancelled
/// prompt). `convert` applies the flow's parse mode to the selected paths;
/// returning `None` marks the invalid selection.
///
/// Pure and total: every result shape maps to an outcome, which is what the
/// unit tests below pin.
pub(crate) fn parse_picker_outcome<T, E>(
    awaited: Result<Result<Option<Vec<PathBuf>>, anyhow::Error>, E>,
    convert: impl FnOnce(Vec<PathBuf>) -> Option<Vec<T>>,
) -> PickerOutcome<T> {
    match awaited {
        Ok(Ok(Some(paths))) => match convert(paths) {
            Some(converted) => PickerOutcome::Selected(converted),
            None => PickerOutcome::InvalidSelection,
        },
        // A cancelled prompt and a dropped task answer are both a cancel.
        Ok(Ok(None)) | Err(_) => PickerOutcome::Cancelled,
        Ok(Err(err)) => PickerOutcome::Failed(err.to_string()),
    }
}

/// The shared prompt+parse stage: queues the platform prompt, awaits the
/// answer, and parses it into a [picker outcome]. The flow keeps its own
/// handling of the outcome.
pub(crate) async fn prompt_and_parse<T>(
    cx: &AsyncApp,
    options: PathPromptOptions,
    convert: impl FnOnce(Vec<PathBuf>) -> Option<Vec<T>>,
) -> PickerOutcome<T> {
    let picked = cx.update(|app| app.prompt_for_paths(options));
    parse_picker_outcome(picked.await, convert)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path(s: &str) -> PathBuf {
        PathBuf::from(s)
    }

    /// A cancelled prompt (the platform answered `None`) and a dropped task
    /// answer (the outer `Err`) both map to [`PickerOutcome::Cancelled`]. The
    /// outer error type is the oneshot's cancellation; any error stands in for
    /// it because the parse discards it.
    #[test]
    fn parse_maps_cancel_from_none_and_dropped_task() {
        assert!(matches!(
            parse_picker_outcome::<PathBuf, ()>(Ok(Ok(None)), keep_paths),
            PickerOutcome::Cancelled
        ));
        assert!(matches!(
            parse_picker_outcome::<PathBuf, ()>(Err(()), keep_paths),
            PickerOutcome::Cancelled
        ));
    }

    /// A platform failure maps to [`PickerOutcome::Failed`] carrying the
    /// error's message.
    #[test]
    fn parse_maps_platform_failure_to_failed_message() {
        let outcome = parse_picker_outcome::<PathBuf, ()>(
            Ok(Err(anyhow::anyhow!("the portal exploded"))),
            keep_paths,
        );
        match outcome {
            PickerOutcome::Failed(message) => assert_eq!(message, "the portal exploded"),
            other => panic!("expected Failed, got {other:?}"),
        }
    }

    /// The raw parse keeps the selected paths untouched.
    #[test]
    fn parse_keeps_raw_paths_selected() {
        let paths = vec![path("/a"), path("/b")];
        match parse_picker_outcome::<PathBuf, ()>(Ok(Ok(Some(paths.clone()))), keep_paths) {
            PickerOutcome::Selected(got) => assert_eq!(got, paths),
            other => panic!("expected Selected, got {other:?}"),
        }
    }

    /// An empty selection is `Selected(vec![])`, distinct from `Cancelled`.
    #[test]
    fn parse_empty_selection_is_selected_not_cancelled() {
        match parse_picker_outcome::<PathBuf, ()>(Ok(Ok(Some(vec![]))), keep_paths) {
            PickerOutcome::Selected(paths) => assert!(paths.is_empty()),
            other => panic!("expected Selected, got {other:?}"),
        }
    }

    /// The UTF-8 parse validates every selected path.
    #[test]
    fn parse_validates_utf8_selection() {
        let paths = vec![path("/a"), path("/b")];
        match parse_picker_outcome::<String, ()>(Ok(Ok(Some(paths))), validated_dirs) {
            PickerOutcome::Selected(dirs) => assert_eq!(dirs, vec!["/a", "/b"]),
            other => panic!("expected Selected, got {other:?}"),
        }
    }

    /// A non-UTF-8 path invalidates the selection.
    #[cfg(unix)]
    #[test]
    fn parse_invalid_selection_on_non_utf8_path() {
        use std::ffi::OsString;
        use std::os::unix::ffi::OsStringExt;

        let bad = PathBuf::from(OsString::from_vec(vec![0xff, 0xfe]));
        let outcome = parse_picker_outcome::<String, ()>(Ok(Ok(Some(vec![bad]))), validated_dirs);
        assert!(matches!(outcome, PickerOutcome::InvalidSelection));
    }

    /// The UTF-8 parse breaks on the first invalid path (the old commands'
    /// loop): a valid path before an invalid one still invalidates.
    #[cfg(unix)]
    #[test]
    fn parse_invalid_selection_breaks_on_first_bad_path() {
        use std::ffi::OsString;
        use std::os::unix::ffi::OsStringExt;

        let bad = PathBuf::from(OsString::from_vec(vec![0xff]));
        let outcome = parse_picker_outcome::<String, ()>(
            Ok(Ok(Some(vec![path("/ok"), bad, path("/after")]))),
            validated_dirs,
        );
        assert!(matches!(outcome, PickerOutcome::InvalidSelection));
    }
}
