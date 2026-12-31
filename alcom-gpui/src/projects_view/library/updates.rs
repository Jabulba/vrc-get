// SPDX-License-Identifier: MPL-2.0

//! Application update overlay shared by the full workspace and Setup.

mod content;
#[cfg(test)]
mod tests;

use super::*;
use crate::updater::{
    ALCOM_WEBSITE_URL, InstallProblem, shows_download_button, shows_download_link,
};
use gpui::{Image, ImageFormat, ObjectFit, StyledImage, img, rgb, rgba};
use resources::{column, line};
use std::sync::LazyLock;
use style::{Tone, logo, mark};

const CHANGELOG: &str = "https://github.com/vrc-get/vrc-get/blob/master/vrc-get-gui/CHANGELOG.md";
static ARCTIC: LazyLock<Arc<Image>> = LazyLock::new(|| {
    Arc::new(Image::from_bytes(
        ImageFormat::Png,
        include_bytes!("updates/arctic.png").to_vec(),
    ))
});

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Dismiss,
    Close,
    Later,
    Done,
    Install,
    DownloadPage,
    Changelog,
    Retry,
    RetryDownload,
    CheckAgain,
}

fn footer_actions(flow: &UpdateFlow) -> &'static [Action] {
    use Action::*;
    match flow {
        UpdateFlow::Confirming(update) if shows_download_button(update.status) => &[Later, Install],
        UpdateFlow::Confirming(update) if shows_download_link(update.status) => {
            &[Close, DownloadPage]
        }
        UpdateFlow::Confirming(_) => &[Close],
        UpdateFlow::UpToDate | UpdateFlow::Complete => &[Done],
        UpdateFlow::CheckFailed => &[Close, Retry],
        UpdateFlow::InstallFailed {
            problem: InstallProblem::Interrupted,
            ..
        } => &[Close, RetryDownload],
        UpdateFlow::InstallFailed { .. } => &[Close, CheckAgain],
        UpdateFlow::Checking => &[Close],
        _ => &[],
    }
}

fn title(flow: &UpdateFlow, lang: crate::i18n::Language) -> &'static str {
    match flow {
        UpdateFlow::Idle => "",
        UpdateFlow::Checking => lang.ui("updates.checking_for_updates"),
        UpdateFlow::Confirming(_) => lang.ui("updates.update_available"),
        UpdateFlow::Downloading { .. } => lang.ui("updates.downloading_update"),
        UpdateFlow::Installing { .. } => lang.ui("updates.installing_update"),
        UpdateFlow::Relaunching { .. } => lang.ui("updates.relaunching_alcom"),
        UpdateFlow::UpToDate => lang.ui("updates.alcom_is_up_to_date"),
        UpdateFlow::Complete => lang.ui("updates.update_complete"),
        UpdateFlow::CheckFailed => lang.ui("updates.couldnt_check_for_updates"),
        UpdateFlow::InstallFailed { problem, .. } => match problem {
            InstallProblem::Interrupted => lang.ui("common.download_interrupted"),
            InstallProblem::Verification => lang.ui("updates.couldnt_verify_the_update"),
            InstallProblem::Installation => lang.ui("updates.couldnt_install_the_update"),
            InstallProblem::Expired => lang.ui("updates.update_offer_expired"),
        },
    }
}

impl ProjectsView {
    fn update_action(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        match action {
            Action::Dismiss | Action::Close | Action::Later | Action::Done => {
                self.close_update(window, cx)
            }
            Action::Install => self.start_update_install(cx),
            Action::Retry | Action::RetryDownload | Action::CheckAgain => self.retry_update(cx),
            Action::Changelog | Action::DownloadPage => {
                let target = if action == Action::Changelog {
                    CHANGELOG
                } else {
                    ALCOM_WEBSITE_URL
                };
                if let Err(err) = os::open_that(target) {
                    self.push_toast(ToastKind::Error, err.to_string(), cx);
                }
            }
        }
    }

    pub(in crate::projects_view) fn update_overlay(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let flow = self.update_dialog.as_ref()?;
        if matches!(flow, UpdateFlow::Idle) {
            return None;
        }
        let (c, s) = self.library_metrics(window);
        let focus = self
            .update_dialog_dismiss_fh
            .get_or_insert_with(|| cx.focus_handle())
            .clone();
        if self.pending_update_dialog_focus || !focus.is_focused(window) {
            self.pending_update_dialog_focus = false;
            if !focus.is_focused(window) {
                self.updates.previous_focus = window.focused(cx);
                focus.focus(window, cx);
            }
        }
        let width = f32::from(window.viewport_size().width);
        let small = width <= 490.;
        let tiny = width <= 370.;
        let pad = if tiny {
            13.
        } else if small {
            17.
        } else if s.compact {
            21.
        } else {
            26.
        };
        let buttons = footer_actions(flow);
        let notes = match flow {
            UpdateFlow::Confirming(update) => update
                .release_notes
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty()),
            _ => None,
        };
        let mut actions = buttons.to_vec();
        if notes.is_some() {
            actions.push(Action::Changelog);
        }
        if !flow.locked() {
            actions.push(Action::Dismiss);
        }
        let modal = Modal {
            c,
            s,
            small,
            tiny,
            pad,
            selected: self.updates.selected.and_then(|i| actions.get(i)).copied(),
        };
        let banner = modal.banner(self, flow, cx);
        let body = modal.content(self, flow, notes, cx);
        let locked = flow.locked();
        let card = column()
            .id("alcom-update")
            .role(gpui::Role::Dialog)
            .aria_label(title(flow, self.language))
            .debug_selector(|| "update-dialog".into())
            .track_focus(&focus)
            .on_action(|_: &RefreshProjects, _, cx| cx.stop_propagation())
            .on_action(|_: &FocusSearch, _, cx| cx.stop_propagation())
            .on_action(|_: &CycleLanguageNext, _, cx| cx.stop_propagation())
            .on_action(|_: &CycleLanguagePrevious, _, cx| cx.stop_propagation())
            .max_h(window.viewport_size().height * 0.90)
            .w(px((width * 0.94).min(570.)))
            .bg(c.card)
            .text_color(c.text)
            .text_size(px(14.))
            .line_height(px(21.))
            .rounded(px(16.))
            .overflow_hidden()
            .shadow_xl()
            .on_key_down(cx.listener(move |v, e: &gpui::KeyDownEvent, w, cx| {
                cx.stop_propagation();
                if locked {
                    return;
                }
                match e.keystroke.key.as_str() {
                    "escape" => v.close_update(w, cx),
                    "tab" => {
                        let n = actions.len();
                        let index = match (v.updates.selected, e.keystroke.modifiers.shift) {
                            (None, false) => 0,
                            (None, true) => n - 1,
                            (Some(i), false) => (i + 1) % n,
                            (Some(i), true) => (i + n - 1) % n,
                        };
                        v.updates.selected = Some(index);
                        cx.notify();
                    }
                    "enter" | "space" => {
                        if let Some(&action) = v.updates.selected.and_then(|i| actions.get(i)) {
                            v.update_action(action, w, cx);
                        }
                    }
                    _ => {}
                }
            }))
            .when(!locked, |d| {
                d.on_mouse_down_out(cx.listener(|v, _, w, cx| v.close_update(w, cx)))
            })
            .child(
                column()
                    .id(SharedString::from(title(flow, self.language)))
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(banner)
                    .child(body),
            )
            .children(modal.install_notice(self, flow))
            .when(!buttons.is_empty(), |d| {
                d.child(
                    line()
                        .flex_shrink_0()
                        .flex_wrap()
                        .justify_end()
                        .gap(px(if small { 6. } else { 8. }))
                        .px(px(pad))
                        .py(px(if small { 12. } else { 15. }))
                        .rounded_b(px(16.))
                        .border_t_1()
                        .border_color(c.border)
                        .bg(c.field)
                        .children(buttons.iter().map(|action| modal.button(*action, cx))),
                )
            });
        Some(
            line()
                .id("update-shade")
                .absolute()
                .inset_0()
                .occlude()
                .justify_center()
                .bg(rgba(0x03050db5))
                .child(card),
        )
    }
}

#[derive(Clone, Copy)]
struct Modal {
    c: Palette,
    s: Size,
    small: bool,
    tiny: bool,
    pad: f32,
    selected: Option<Action>,
}

impl Modal {
    fn button(self, action: Action, cx: &mut Context<ProjectsView>) -> Stateful<Div> {
        use Action::*;
        let c = self.c;
        let (id, label, icon, tone) = match action {
            Dismiss => ("update-dismiss", "", Some(Icon::X), Tone::Bare),
            Close => (
                "update-close",
                self.c.language.ui("common.close"),
                None,
                Tone::Outline,
            ),
            Later => (
                "update-later",
                self.c.language.ui("updates.later"),
                None,
                Tone::Outline,
            ),
            Done => (
                "update-done",
                self.c.language.ui("common.done"),
                None,
                Tone::Outline,
            ),
            Install => (
                "update-install",
                self.c.language.ui("updates.install_and_restart"),
                Some(Icon::ArrowDownToLine),
                Tone::Primary,
            ),
            DownloadPage => (
                "update-download-page",
                self.c.language.ui("updates.open_download_page"),
                Some(Icon::ExternalLink),
                Tone::Primary,
            ),
            Changelog => (
                "update-changelog",
                self.c.language.ui("updates.full_changelog"),
                Some(Icon::ExternalLink),
                Tone::Bare,
            ),
            Retry => (
                "update-retry",
                self.c.language.ui("common.try_again"),
                Some(Icon::RefreshCw),
                Tone::Primary,
            ),
            RetryDownload => (
                "update-retry",
                self.c.language.ui("updates.retry_download"),
                Some(Icon::RefreshCw),
                Tone::Primary,
            ),
            CheckAgain => (
                "update-retry",
                self.c.language.ui("common.check_again"),
                Some(Icon::RefreshCw),
                Tone::Primary,
            ),
        };
        let (palette, height) = match action {
            Dismiss => (
                Palette {
                    sub: rgb(0xffffff),
                    hover: rgba(0x07142ac0),
                    ..c
                },
                30.,
            ),
            Changelog => (
                Palette {
                    sub: c.accent,
                    hover: c.wash,
                    ..c
                },
                28.,
            ),
            _ => (c, self.s.control),
        };
        let glyph = icon.filter(|_| !(self.tiny && matches!(tone, Tone::Primary)));
        palette
            .button(id, label, glyph, tone, height)
            .when(action == Dismiss, |d| {
                d.aria_label(self.c.language.ui("updates.close_update"))
            })
            .when(self.selected == Some(action), |d| {
                d.aria_active_descendant()
            })
            .debug_selector(move || id.into())
            .flex_shrink_0()
            .when(self.small, |b| {
                b.px(px(if self.tiny { 8. } else { 10. }))
                    .text_size(px(13.))
            })
            .when(action == Changelog, |b| {
                b.px(px(4.))
                    .text_size(px(13.))
                    .gap(px(5.))
                    .flex_row_reverse()
            })
            .when(action == Dismiss, |b| {
                b.absolute()
                    .top(px(14.))
                    .right(px(14.))
                    .px_0()
                    .bg(rgba(0x07142a99))
                    .border_color(rgba(0xffffff25))
            })
            .when(self.selected == Some(action), |b| {
                b.border_2()
                    .border_color(palette.text)
                    .when(matches!(action, Later | Close | Done), |b| b.bg(c.wash))
            })
            .on_click(cx.listener(move |v, _, w, cx| {
                cx.stop_propagation();
                v.update_action(action, w, cx);
            }))
    }

    fn banner(self, v: &ProjectsView, flow: &UpdateFlow, cx: &mut Context<ProjectsView>) -> Div {
        let beta = v.updates.beta;
        let (ink, fill, border) = if beta {
            (0xe8dfff, 0x443879cc, 0xc7aeff50)
        } else {
            (0x8af6d9, 0x125153af, 0x77ffdd40)
        };
        let brand = line()
            .gap(px(8.))
            .h(px(24.))
            .text_size(px(15.))
            .font_weight(FontWeight::EXTRA_BOLD)
            .child(logo().text_color(rgb(0x78ebd1)).w(px(22.)).h(px(24.)))
            .child("ALCOM")
            .child(
                div()
                    .text_size(px(11.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .line_height(px(17.))
                    .rounded_full()
                    .border_1()
                    .border_color(rgba(border))
                    .px(px(9.))
                    .py(px(2.))
                    .bg(rgba(fill))
                    .text_color(rgb(ink))
                    .child(if beta {
                        self.c.language.ui("updates.beta")
                    } else {
                        self.c.language.ui("updates.stable")
                    }),
            );
        let offer = flow.update();
        let current = offer.map(|u| &u.current_version).unwrap_or(&v.app_version);
        let versions = line()
            .gap(px(if self.tiny { 7. } else { 10. }))
            .flex_wrap()
            .text_color(rgb(0xd3ddeb))
            .font_weight(FontWeight::MEDIUM)
            .child(self.c.language.message(
                "updates.current_version",
                crate::i18n::Values::new().var("current", (current).to_string()),
            ))
            .when_some(offer, |d, u| {
                d.child(mark(Icon::ArrowRight, 16., rgb(0xd3ddeb))).child(
                    div()
                        .min_w_0()
                        .text_color(rgb(0xffffff))
                        .font_weight(FontWeight::BOLD)
                        .child(u.latest_version.clone()),
                )
            });
        column()
            .relative()
            .flex_shrink_0()
            .overflow_hidden()
            .rounded_t(px(16.))
            .bg(rgb(0x10192a))
            .px(px(self.pad))
            .py(px(if self.s.compact {
                17.
            } else if self.small {
                19.
            } else {
                24.
            }))
            .text_color(rgb(0xffffff))
            .child(
                img(ARCTIC.clone())
                    .absolute()
                    .inset_0()
                    .size_full()
                    .object_fit(ObjectFit::Cover)
                    .rounded_t(px(16.)),
            )
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded_t(px(16.))
                    .bg(linear_gradient(
                        90.,
                        linear_color_stop(rgba(0x0d172df2), if self.small { 0.05 } else { 0.20 }),
                        linear_color_stop(
                            rgba(if self.small { 0x09182f75 } else { 0x07142a10 }),
                            if self.small { 1. } else { 0.8 },
                        ),
                    )),
            )
            .child(brand)
            .child(
                div()
                    .mt(px(15.))
                    .mb(px(6.))
                    .text_size(px(if self.small { 24. } else { 28. }))
                    .line_height(px(if self.small { 29. } else { 34. }))
                    .font_weight(FontWeight::BOLD)
                    .child(title(flow, self.c.language)),
            )
            .child(versions)
            .when(!flow.locked(), |d| {
                d.child(self.button(Action::Dismiss, cx))
            })
    }
}
