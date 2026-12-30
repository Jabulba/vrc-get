/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! The update dialog's content — the view half of the
//! updater UX (ticket #020).
//!
//! The shipping GUI hangs `CheckForUpdateMessage` off its dialog host and
//! emits toasts through react-toastify; the projects view hosts the dialog
//! (and inlines the no-update toast), so this module provides the dialog
//! content builder the host consumes:
//!
//! - [`update_dialog_title`] and [`update_dialog_content`] render the dialog
//!   for an [`UpdateFlow`] state: the status message (rich, `<br>` parity),
//!   the version lines, the changelog with its link segments
//!   ([`split_release_notes`]), the download progress bar, the relaunch
//!   message, and the footer buttons whose visibility mirrors the old UI's
//!   `withDownloadButton` / `withDownloadLink` rules.
//!
//! Clicks are seams: the host supplies the close/download/open-url callbacks
//! (the shipping GUI closes the dialog, starts the install, and calls
//! `util_open_url` there). One old-UI detail has no kit equivalent yet and
//! is a residual for the host tickets: per-run link **clicks** inside rich
//! status messages (the kit's rich renderer underlines `<ExternalLink>` runs
//! but cannot fire callbacks from them).

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{Div, ElementId, FocusHandle, SharedString, Stateful, StyledText, div, px, svg};

use alcom_core::updater::UpdaterStatus;

use super::{
    ALCOM_WEBSITE_URL, AvailableUpdate, DownloadProgressState, NO_DESCRIPTION_PROVIDED,
    NoteSegment, UpdateFlow, keys, localize_disabled_message, shows_download_button,
    shows_download_link, split_release_notes, status_message_key,
};
use crate::i18n::{Language, LocaleSet, RichStyle, Values, parse_rich_text};
use crate::projects::icons::{Icon, svg_bytes};
use crate::theme::Theme;
use crate::widgets::button::Button;
use crate::widgets::progress::Progress;
use crate::widgets::{WindowAction, focus_ring};

/// The dialog's click seams. The shipping GUI's handlers: Dismiss closes the
/// dialog, "Download & Update!" starts the install, and the download-page
/// button plus the changelog links call `util_open_url`.
pub struct UpdateDialogCallbacks {
    /// Escape, outside clicks, and the Dismiss button.
    pub on_close: Rc<WindowAction>,
    /// "Download & Update!": the host starts the install flow.
    pub on_download: Rc<WindowAction>,
    /// Opens a URL in the system browser (the host applies the shipping
    /// GUI's `safe_url` http/https check inside).
    pub on_open_url: Rc<dyn Fn(&str)>,
}

/// The dialog title (`check update:dialog:title` — "ALCOM Updates"). The old
/// UI renders it through `<Trans>`; the shipped value carries no markup, so
/// the plain translation is identical.
pub fn update_dialog_title(locales: &LocaleSet, language: Language) -> SharedString {
    label(locales, language, keys::DIALOG_TITLE)
}

/// The dialog content for `flow`: the confirming body with its footer, the
/// downloading body with its progress bar, or the relaunch message.
///
/// [`UpdateFlow::Idle`] renders nothing — the host keeps the dialog closed
/// in that state.
pub fn update_dialog_content(
    flow: &UpdateFlow,
    locales: &LocaleSet,
    language: Language,
    theme: &Theme,
    callbacks: &UpdateDialogCallbacks,
    dismiss_focus: &FocusHandle,
) -> Div {
    match flow {
        UpdateFlow::Idle
        | UpdateFlow::Checking
        | UpdateFlow::UpToDate
        | UpdateFlow::CheckFailed
        | UpdateFlow::InstallFailed { .. }
        | UpdateFlow::Complete => div(),
        UpdateFlow::Confirming(update) => {
            confirming_content(update, locales, language, theme, callbacks, dismiss_focus)
        }
        UpdateFlow::Downloading { progress, .. } => {
            downloading_content(progress, locales, language, theme)
        }
        UpdateFlow::Installing { .. } | UpdateFlow::Relaunching { .. } => {
            relaunching_content(locales, language, theme)
        }
    }
}

/// The confirming state: status message, version lines, changelog, and the
/// footer buttons.
///
/// Layout parity with `CheckForUpdateMessage.tsx`: the old UI stacks bare
/// `<p>`/`<h3>` blocks (tailwind preflight zeroes their margins) — body text
/// at 16px, the changelog heading at 18px with the body's weight, no extra
/// spacing inside the body — and a `gap-2` footer row aligned to the end
/// (the old UI's mobile `flex-col-reverse` has no gpui equivalent; the
/// dialog is desktop-sized). The kit panel supplies the `gap-4` between the
/// title and this content, and the host supplies the gap between the body
/// and the footer through the panel's own rhythm… the body and footer are
/// one column here, separated by the footer's leading `sp_4` gap to match
/// the old panel's section spacing.
fn confirming_content(
    update: &AvailableUpdate,
    locales: &LocaleSet,
    language: Language,
    theme: &Theme,
    callbacks: &UpdateDialogCallbacks,
    dismiss_focus: &FocusHandle,
) -> Div {
    let body = div()
        .flex()
        .flex_col()
        .text_size(theme.typography.base)
        .text_color(theme.colors.foreground)
        .child(status_message(update, locales, language, theme))
        .child(version_line(
            locales,
            language,
            keys::CURRENT_VERSION,
            &update.current_version,
        ))
        .child(version_line(
            locales,
            language,
            keys::LATEST_VERSION,
            &update.latest_version,
        ))
        // h3: text-lg, weight inherited (globals.css re-enables the size only).
        .child(div().text_size(theme.typography.lg).child(plain(
            locales,
            language,
            keys::CHANGELOG,
        )))
        .child(notes_paragraph(
            update
                .release_notes
                .as_deref()
                .unwrap_or(NO_DESCRIPTION_PROVIDED),
            callbacks,
            theme,
        ));

    // DialogFooter: `flex gap-2 sm:flex-row sm:justify-end` — DOM order is
    // the visual order on desktop: Dismiss, Update, Open Download Page.
    let mut footer = div()
        .flex()
        .flex_row()
        .justify_end()
        .gap(theme.spacing.sp_2)
        .pt(theme.spacing.sp_4);
    footer = footer.child(dismiss_button(
        locales,
        language,
        theme,
        callbacks,
        dismiss_focus,
    ));
    if shows_download_button(update.status) {
        footer = footer.child(update_button(locales, language, theme, callbacks));
    }
    if shows_download_link(update.status) {
        footer = footer.child(download_page_button(locales, language, theme, callbacks));
    }

    div().flex().flex_col().child(body).child(footer)
}

/// The status message paragraph. The shipping GUI renders every status
/// message through `<Trans>` (rich: `<br>`, `<b>`, `<i>`, `<code>`), and the
/// UpdaterDisabled case appends a `<br />` plus the externally localized
/// hint — rich when the packager provided one for the locale chain, the
/// fallback key's plain translation otherwise.
fn status_message(
    update: &AvailableUpdate,
    locales: &LocaleSet,
    language: Language,
    theme: &Theme,
) -> Div {
    let style = RichStyle {
        base_color: theme.colors.foreground.into(),
        chip_background: theme.colors.secondary.into(),
        chip_foreground: theme.colors.secondary_foreground.into(),
        ..Default::default()
    };
    let base = locales.translate_rich(language, status_message_key(update.status), &Values::new());
    let mut message = div().child(style.styled_text(&base));
    if update.status == UpdaterStatus::UpdaterDisabled {
        let hint: StyledText =
            match localize_disabled_message(&update.updater_disabled_messages, language) {
                // The old UI renders the external message through `<Trans>` with
                // the ExternalLink component: rich text, never raw markup.
                Some(external) => {
                    let rich = parse_rich_text(&external);
                    style.styled_text(&rich)
                }
                None => plain(locales, language, keys::UPDATER_DISABLED_FALLBACK),
            };
        // The `<br />` between base and hint: stacked blocks are the line
        // break in the kit's flow layout.
        message = message.child(hint);
    }
    message
}

/// One version line: `<p>{tc(label)} {version}</p>`. The shipped labels
/// carry no markup ("Current Version:"), so the old UI's `<Trans>` render
/// and a plain translation coincide; label and version form one paragraph.
fn version_line(locales: &LocaleSet, language: Language, key: &str, version: &str) -> Div {
    let label = locales.t(language, key, &Values::new());
    div().child(StyledText::new(format!("{label} {version}")))
}

/// The changelog paragraph: `p.whitespace-pre-wrap` over `LinkedText`. The
/// old UI flows the whole description as one pre-wrap paragraph with inline
/// links, blank lines separating paragraphs. gpui has no inline layout, so
/// each paragraph becomes a wrap row of text/link boxes (the extraction
/// split then matches the old DOM's text nodes), and the paragraph break
/// rides as a trailing newline in the row's last text box — the pre-wrap
/// blank line, which also carries the row's height. A paragraph ending in
/// a link carries no text box to hang the break on, so the break rides as
/// a standalone newline box — the same line-splitting mechanism. Each link
/// appends the lucide external-link glyph the old `ExternalLink` renders
/// (`inline ml-1 size-[1.1em] align-text-top`); gpui has no inline layout,
/// so the glyph sits in the link's flex row, and the underline styles text
/// only, leaving the glyph un-underlined like the old DOM.
fn notes_paragraph(notes: &str, callbacks: &UpdateDialogCallbacks, theme: &Theme) -> Div {
    let paragraphs: Vec<&str> = notes
        .split("\n\n")
        .filter(|paragraph| !paragraph.is_empty())
        .collect();
    let mut column = div().flex().flex_col();
    for (paragraph_index, paragraph) in paragraphs.iter().enumerate() {
        let last_paragraph = paragraph_index + 1 == paragraphs.len();
        let segments = split_release_notes(paragraph);
        let last_text_index = segments
            .iter()
            .rposition(|segment| matches!(segment, NoteSegment::Text(_)));
        let ends_in_link = !last_paragraph && matches!(segments.last(), Some(NoteSegment::Link(_)));
        let mut row = div().flex().flex_wrap().items_start();
        for (index, segment) in segments.into_iter().enumerate() {
            match segment {
                NoteSegment::Text(text) => {
                    let text = if !last_paragraph && Some(index) == last_text_index {
                        format!("{text}\n")
                    } else {
                        text
                    };
                    row = row.child(StyledText::new(text));
                }
                NoteSegment::Link(url) => {
                    let on_open_url = Rc::clone(&callbacks.on_open_url);
                    let link_text = StyledText::new(url.clone());
                    let foreground = theme.colors.foreground;
                    row = row.child(
                        div()
                            .id(ElementId::named_usize(
                                SharedString::from("update-dialog-note-link"),
                                index,
                            ))
                            .underline()
                            .cursor_pointer()
                            .on_click(move |_, _, _| {
                                on_open_url(&url);
                            })
                            .flex()
                            .items_start()
                            .child(link_text)
                            .child(
                                div().ml(theme.spacing.sp_1).w(px(17.6)).h(px(17.6)).child(
                                    svg()
                                        .data(&svg_bytes(Icon::ExternalLink, foreground))
                                        .text_color(foreground)
                                        .w_full()
                                        .h_full(),
                                ),
                            ),
                    );
                }
            }
        }
        if ends_in_link {
            row = row.child(StyledText::new("\n"));
        }
        column = column.child(row);
    }
    column
}

/// The downloading state: the downloading message over the progress bar
/// (`value` = downloaded bytes, `max` = the announced or estimated total —
/// the kit computes the clamped fraction like the old component).
fn downloading_content(
    progress: &DownloadProgressState,
    locales: &LocaleSet,
    language: Language,
    theme: &Theme,
) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(theme.spacing.sp_2)
        .text_size(theme.typography.base)
        .text_color(theme.colors.foreground)
        .child(plain(locales, language, keys::DOWNLOADING))
        .child(
            Progress::new("update-dialog-progress")
                .value(progress.downloaded as f64)
                .max(progress.total as f64)
                .build(theme),
        )
}

/// The relaunching state: the waiting-for-relaunch message alone (the old
/// UI's `waitingForRelaunch`).
fn relaunching_content(locales: &LocaleSet, language: Language, theme: &Theme) -> Div {
    div()
        .flex()
        .flex_col()
        .text_size(theme.typography.base)
        .text_color(theme.colors.foreground)
        .child(plain(locales, language, keys::RELAUNCHING))
}

fn dismiss_button(
    locales: &LocaleSet,
    language: Language,
    theme: &Theme,
    callbacks: &UpdateDialogCallbacks,
    dismiss_focus: &FocusHandle,
) -> Stateful<Div> {
    let on_close = Rc::clone(&callbacks.on_close);
    // The old radix dialog auto-focuses its first focusable element and
    // the baseline shows the ring around Dismiss. gpui's `focus-visible`
    // ring needs keyboard modality (the window starts on mouse), so the
    // ring rides `.focus()` — on whenever the handle is focused, which
    // the host sets when the dialog opens. The click-open case has no
    // old-UI oracle; the seeded captures match the baseline.
    Button::new(
        "update-dialog-dismiss",
        label(locales, language, keys::DISMISS),
    )
    .on_click(move |_, window, cx| on_close(window, cx))
    .focus_handle(dismiss_focus)
    .build(theme)
    .focus(|style| {
        style.shadow(vec![focus_ring(
            theme.colors.derived_focus_ring,
            theme.spacing.ring_width,
        )])
    })
}

fn update_button(
    locales: &LocaleSet,
    language: Language,
    theme: &Theme,
    callbacks: &UpdateDialogCallbacks,
) -> Stateful<Div> {
    let on_download = Rc::clone(&callbacks.on_download);
    Button::new(
        "update-dialog-update",
        label(locales, language, keys::UPDATE),
    )
    .on_click(move |_, window, cx| on_download(window, cx))
    .build(theme)
}

fn download_page_button(
    locales: &LocaleSet,
    language: Language,
    theme: &Theme,
    callbacks: &UpdateDialogCallbacks,
) -> Stateful<Div> {
    let on_open_url = Rc::clone(&callbacks.on_open_url);
    Button::new(
        "update-dialog-download-page",
        label(locales, language, keys::OPEN_DOWNLOAD_PAGE),
    )
    .on_click(move |_, _, _| {
        // The shipping GUI: `utilOpenUrl("https://an12.net/alcom/")`.
        on_open_url(ALCOM_WEBSITE_URL);
    })
    .build(theme)
}

/// A resolved locale string as a [`SharedString`] (button labels and the
/// dialog title). The shipped values for these carry no markup, so the old
/// UI's `<Trans>` render and a plain translation coincide.
fn label(locales: &LocaleSet, language: Language, key: &'static str) -> SharedString {
    locales.t(language, key, &Values::new()).into_owned().into()
}

/// A resolved locale string as styled text (body paragraphs).
fn plain(locales: &LocaleSet, language: Language, key: &'static str) -> StyledText {
    StyledText::new(locales.t(language, key, &Values::new()).into_owned())
}

// ---------------------------------------------------------------------------
// View tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{Language, LocaleSet};

    fn locales() -> LocaleSet {
        LocaleSet::embedded().expect("the embedded locales parse")
    }

    #[test]
    fn dialog_title_resolves_to_the_shipped_string() {
        let title = update_dialog_title(&locales(), Language::En);
        assert_eq!(title.to_string(), "ALCOM Updates");
    }
}
