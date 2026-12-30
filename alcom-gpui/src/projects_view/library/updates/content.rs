// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::updater::{
    AvailableUpdate, DownloadProgressState, NoteSegment, localize_disabled_message,
    split_release_notes,
};
use alcom_core::updater::UpdaterStatus;
use gpui::{
    Animation, AnimationExt, HighlightStyle, InteractiveText, StyledText, UnderlineStyle, relative,
};

impl Modal {
    pub(super) fn content(
        self,
        v: &ProjectsView,
        flow: &UpdateFlow,
        notes: Option<&str>,
        cx: &mut Context<ProjectsView>,
    ) -> Div {
        let c = self.c;
        let body = column()
            .flex_shrink_0()
            .px(px(self.pad))
            .py(px(self.body_padding()));
        let message = |text: String| div().min_w_0().text_color(c.sub).child(text);
        let channel = if v.updates.beta { "beta" } else { "stable" };
        match flow {
            UpdateFlow::Idle => body,
            UpdateFlow::Checking => body
                .child(message(format!("Checking the {channel} channel…")))
                .child(self.progress(None)),
            UpdateFlow::Confirming(update) => body
                .child(self.release_notes(notes, cx))
                .when(!shows_download_button(update.status), |body| {
                    body.child(self.guidance(v, update))
                }),
            UpdateFlow::UpToDate => body.child(message(format!(
                "There are no newer releases on the {channel} channel."
            ))),
            UpdateFlow::CheckFailed => body.child(self.error(format!(
                "Couldn’t get release information. Check your connection and try again. \
                 You’re still running ALCOM {}.",
                v.app_version
            ))),
            UpdateFlow::InstallFailed { update, problem } => {
                let detail = match problem {
                    InstallProblem::Interrupted => {
                        "The download stopped before it finished. Check your connection and try again."
                    }
                    InstallProblem::Verification => {
                        "The downloaded file failed verification. ALCOM did not install it."
                    }
                    InstallProblem::Installation => {
                        "The installer could not finish. Check the logs for details before trying again."
                    }
                    InstallProblem::Expired => {
                        "Check again to review the latest release before installing."
                    }
                };
                body.child(self.error(format!(
                    "{detail} You’re still running ALCOM {}.",
                    update.current_version
                )))
            }
            UpdateFlow::Downloading { update, progress } => {
                let (amount, fraction) = transfer(*progress);
                let version = div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(format!("ALCOM {}", update.latest_version));
                body.child(
                    line()
                        .flex_wrap()
                        .gap(px(4.))
                        .justify_between()
                        .child(version)
                        .child(div().text_size(px(13.)).text_color(c.sub).child(amount)),
                )
                .child(self.progress(fraction))
                .child(message(
                    "Keep ALCOM open. It will restart when the update is installed.".into(),
                ))
            }
            UpdateFlow::Installing { update } => body
                .child(message(format!(
                    "Installing ALCOM {}. Keep the app open until it restarts.",
                    update.latest_version
                )))
                .child(self.progress(None)),
            UpdateFlow::Relaunching { update } => {
                body.child(message(format!("Opening ALCOM {}…", update.latest_version)))
            }
            UpdateFlow::Complete => body.child(
                line()
                    .gap(px(10.))
                    .child(mark(Icon::CircleCheck, 20., c.accent))
                    .child(message(format!(
                        "You’re now running ALCOM {}.",
                        v.app_version
                    ))),
            ),
        }
    }

    fn body_padding(self) -> f32 {
        if self.small {
            16.
        } else if self.s.compact {
            17.
        } else {
            22.
        }
    }

    fn error(self, detail: String) -> Div {
        line()
            .gap(px(10.))
            .items_start()
            .text_color(self.c.sub)
            .child(mark(Icon::TriangleAlert, 20., self.c.warning).mt(px(2.)))
            .child(div().flex_1().min_w_0().child(detail))
    }

    fn release_notes(self, notes: Option<&str>, cx: &mut Context<ProjectsView>) -> Div {
        let c = self.c;
        let header = line()
            .flex_wrap()
            .gap(px(4.))
            .justify_between()
            .child(
                div()
                    .text_size(px(if self.small { 16. } else { 17. }))
                    .font_weight(FontWeight::BOLD)
                    .child("What’s new"),
            )
            .when(notes.is_some(), |d| {
                d.child(self.button(Action::Changelog, cx))
            });
        let body = column().gap(px(11.)).child(header);
        let Some(notes) = notes else {
            return body.child(
                div()
                    .text_color(c.sub)
                    .child("No release notes were provided."),
            );
        };
        body.child(
            column()
                .gap(px(if self.s.compact { 6. } else { 9. }))
                .children(notes.lines().enumerate().map(|(i, raw)| {
                    let text = raw.trim();
                    let bullet = ["- ", "* ", "• "].iter().find_map(|p| text.strip_prefix(p));
                    let heading = text.starts_with('#');
                    let label = bullet.unwrap_or_else(|| text.trim_start_matches('#').trim_start());
                    line()
                        .items_start()
                        .gap(px(10.))
                        .flex_shrink_0()
                        .when(bullet.is_some(), |d| {
                            d.child(
                                div()
                                    .size(px(4.))
                                    .ml(px(4.))
                                    .mt(px(9.))
                                    .rounded_full()
                                    .bg(c.accent)
                                    .flex_shrink_0(),
                            )
                        })
                        .when(heading, |d| d.font_weight(FontWeight::SEMIBOLD))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .line_height(px(22.))
                                .child(self.linked_text(i, label, cx)),
                        )
                })),
        )
    }

    /// Keep links in the same text run so notes wrap naturally, including
    /// long lines with multiple links and multibyte labels.
    fn linked_text(self, i: usize, text: &str, cx: &Context<ProjectsView>) -> InteractiveText {
        let mut links = Vec::new();
        let mut ranges = Vec::new();
        let mut at = 0;
        for segment in split_release_notes(text) {
            match segment {
                NoteSegment::Text(label) => at += label.len(),
                NoteSegment::Link(url) => {
                    ranges.push(at..at + url.len());
                    at += url.len();
                    links.push(url);
                }
            }
        }
        let ink = self.c.accent.into();
        let style = HighlightStyle {
            color: Some(ink),
            underline: Some(UnderlineStyle {
                thickness: px(1.),
                color: Some(ink),
                wavy: false,
            }),
            ..Default::default()
        };
        let text = StyledText::new(text.to_owned())
            .with_highlights(ranges.iter().cloned().map(|r| (r, style)));
        let view = cx.entity().downgrade();
        InteractiveText::new(("release-note", i), text).on_click(ranges, move |index, _, cx| {
            if let Err(err) = os::open_that(&links[index]) {
                let _ = view.update(cx, |v, cx| {
                    v.push_toast(ToastKind::Error, err.to_string(), cx)
                });
            }
        })
    }

    /// Keep the source and replacement notice beside Install even when the
    /// changelog is longer than the window. Packager notes can scroll.
    pub(super) fn install_notice(
        self,
        v: &ProjectsView,
        flow: &UpdateFlow,
    ) -> Option<Stateful<Div>> {
        let UpdateFlow::Confirming(update) = flow else {
            return None;
        };
        shows_download_button(update.status).then(|| {
            div()
                .id("update-notice")
                .debug_selector(|| "update-notice".into())
                .flex_shrink_0()
                .px(px(self.pad))
                .pb(px(self.body_padding()))
                .child(self.guidance(v, update))
        })
    }

    fn guidance(self, v: &ProjectsView, update: &AvailableUpdate) -> Div {
        let upstream = v.updater_service.endpoint_for(!v.updates.beta).host_str()
            == Some("vrc-get.anatawa12.com");
        let text = match update.status {
            UpdaterStatus::Updatable if upstream => {
                "Installing upstream ALCOM will replace this GPUI build and restart the app.".into()
            }
            UpdaterStatus::Updatable => {
                "ALCOM will restart automatically after the download.".into()
            }
            UpdaterStatus::NotUpdatable => {
                "This installation requires a manual update. The download page offers upstream ALCOM.".into()
            }
            UpdaterStatus::NoPlatform => {
                "This release has no build for your platform. Check the download page for another compatible build.".into()
            }
            UpdaterStatus::UpdaterDisabled => {
                localize_disabled_message(&update.updater_disabled_messages, v.language)
                    .map(|s| crate::i18n::parse_rich_text(&s).to_plain_text())
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| "Use your package manager to update ALCOM.".into())
            }
        };
        let c = self.c;
        let icon = if shows_download_button(update.status) {
            Icon::RefreshCw
        } else {
            Icon::Info
        };
        line()
            .items_start()
            .gap(px(10.))
            .pt(px(if self.small { 14. } else { 17. }))
            .when(!shows_download_button(update.status), |d| {
                d.mt(px(if self.small { 15. } else { 19. }))
            })
            .border_t_1()
            .border_color(c.border)
            .text_size(px(13.5))
            .text_color(c.sub)
            .child(mark(icon, 16., c.sub).mt(px(2.)))
            .child(div().min_w_0().flex_1().child(text))
    }

    fn progress(self, fraction: Option<f32>) -> Div {
        let track = line()
            .my(px(14.))
            .h(px(8.))
            .overflow_hidden()
            .rounded_full()
            .bg(self.c.border);
        let fill = div().h_full().rounded_full().bg(self.c.accent);
        if let Some(fraction) = fraction {
            return track.child(fill.w(relative(fraction)));
        }
        let bar = fill.w(relative(0.24));
        if !self.c.motion {
            return track.child(bar.mx_auto());
        }
        track.child(bar.with_animation(
            "indeterminate-update",
            Animation::new(Duration::from_millis(1550)).repeat(),
            |bar, t| bar.ml(relative(0.38 * (1. - (std::f32::consts::TAU * t).cos()))),
        ))
    }
}

pub(super) fn transfer(progress: DownloadProgressState) -> (String, Option<f32>) {
    if progress.received_without_length.is_some() || progress.total == 0 {
        let bytes = progress
            .received_without_length
            .unwrap_or(progress.downloaded);
        return (format!("{:.1} MB received", bytes as f64 / 1e6), None);
    }
    let downloaded = (progress.downloaded as u64).min(progress.total);
    let fraction = downloaded as f32 / progress.total as f32;
    let percent = u128::from(downloaded) * 100 / u128::from(progress.total);
    let mb = progress.downloaded as f64 / 1e6;
    let total = progress.total as f64 / 1e6;
    (
        format!("{mb:.1} of {total:.1} MB · {percent}%"),
        Some(fraction),
    )
}
