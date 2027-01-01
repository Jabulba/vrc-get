// SPDX-License-Identifier: MPL-2.0

//! Manual checks and verified installs for the application window.
//! Only the foreground result of an active check may replace the install slot.

use super::*;
use crate::updater::{CheckOutcome, InstallError, InstallProblem, shows_download_button};
use alcom_core::updater::{Error, UpdateProgress, UpdateProgressSink};

#[cfg(not(test))]
use alcom_core::updater::SystemInstaller as Installer;

#[cfg(test)]
struct Installer;

#[cfg(test)]
impl alcom_core::updater::UpdateInstaller for Installer {
    fn install(
        &self,
        _: &alcom_core::updater::InstallRequest<'_>,
    ) -> alcom_core::updater::Result<()> {
        panic!("the window tests must never run an installer")
    }
}

#[derive(Default)]
pub(super) struct Session {
    pub(super) beta: bool,
    pub(super) previous_focus: Option<FocusHandle>,
    pub(super) selected: Option<usize>,
    check: Option<Check>,
}

struct Check {
    _listener: gpui::Task<()>,
    worker: tokio::task::AbortHandle,
}

impl Drop for Check {
    fn drop(&mut self) {
        self.worker.abort();
    }
}

impl ProjectsView {
    /// A shared profile can contain another build's pending update. A build
    /// without a feed cannot have installed it, even if the versions match.
    pub(crate) fn confirm_installed_update(&mut self, cx: &mut Context<Self>) {
        if !self.updater_service.enabled() {
            return;
        }
        let config = self.env.config.get();
        let Some(version) = &config.gpui.pending_update_version else {
            return;
        };
        if version == &self.app_version {
            self.updates.beta = config.release_channel == "beta";
            self.show_update(UpdateFlow::Complete, cx);
        }
        self.write_preferences(cx, |c| c.gpui.pending_update_version = None);
    }

    fn show_update(&mut self, state: UpdateFlow, cx: &mut Context<Self>) {
        self.update_dialog = Some(state);
        self.pending_update_dialog_focus = true;
        self.updates.selected = None;
        cx.notify();
    }

    pub(super) fn close_update(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.update_dialog.as_ref().is_none_or(UpdateFlow::locked) {
            return;
        }
        self.updates.check = None;
        self.update_dialog = None;
        self.pending_update_dialog_focus = false;
        if let Some(focus) = self.updates.previous_focus.take() {
            focus.focus(w, cx);
        } else {
            w.blur(cx);
        }
        cx.notify();
    }

    pub(crate) fn check_for_update(&mut self, cx: &mut Context<Self>) {
        if self.update_dialog.is_some() {
            return;
        }
        // Settings persists edits asynchronously. Snapshot the same channel
        // as the visible toggle even when a save is still in flight.
        self.updates.beta = self
            .settings_form()
            .and_then(|s| s.load.data())
            .map(|data| data.release_channel == "beta")
            .unwrap_or_else(|| self.env.config.get().release_channel == "beta");
        self.library.menu = None;
        self.begin_check(None, cx);
    }

    pub(super) fn retry_update(&mut self, cx: &mut Context<Self>) {
        let version = match &self.update_dialog {
            Some(UpdateFlow::InstallFailed {
                update,
                problem: InstallProblem::Interrupted,
            }) => Some(update.latest_version.clone()),
            Some(UpdateFlow::CheckFailed | UpdateFlow::InstallFailed { .. }) => None,
            _ => return,
        };
        self.begin_check(version, cx);
    }

    fn begin_check(&mut self, retry: Option<String>, cx: &mut Context<Self>) {
        if !self.updater_service.enabled() {
            self.clear_unavailable_update(cx);
            return;
        }
        let service = self.updater_service.clone();
        let stable = !self.updates.beta;
        self.show_update(UpdateFlow::Checking, cx);
        let request = self
            .env
            .tokio
            .spawn(async move { service.fetch(stable, false).await });
        // Dropping this task on Close cancels the check. No slot mutation
        // occurs on the worker, even if the response won the race.
        let worker = request.abort_handle();
        let listener = cx.spawn(async move |view, cx| {
            let result = request.await;
            let _ = view.update(cx, |v, cx| match result {
                Ok(Ok(release)) => {
                    let outcome = v.updater_service.stage(release);
                    v.checked_update(outcome, retry, cx);
                }
                Ok(Err(err)) => {
                    log::error!(gui_toast=false; "Could not check for ALCOM updates: {err}");
                    v.show_update(UpdateFlow::CheckFailed, cx);
                }
                Err(err) => {
                    log::error!(gui_toast=false; "Update check stopped: {err}");
                    v.show_update(UpdateFlow::CheckFailed, cx);
                }
            });
        });
        self.updates.check = Some(Check {
            worker,
            _listener: listener,
        });
    }

    fn checked_update(
        &mut self,
        outcome: CheckOutcome,
        retry: Option<String>,
        cx: &mut Context<Self>,
    ) {
        match outcome {
            CheckOutcome::Disabled => self.clear_unavailable_update(cx),
            CheckOutcome::NoUpdate => {
                self.available_update = None;
                self.show_update(UpdateFlow::UpToDate, cx);
            }
            CheckOutcome::Update(update) => {
                self.available_update = Some(update.latest_version.clone());
                let resume = retry.as_ref() == Some(&update.latest_version)
                    && shows_download_button(update.status);
                self.show_update(UpdateFlow::open(update), cx);
                // install_and_upgrade consumes its slot, including on error.
                // A different version must be confirmed by the user.
                if resume {
                    self.start_update_install(cx);
                }
            }
        }
    }

    fn clear_unavailable_update(&mut self, cx: &mut Context<Self>) {
        self.updates = Session::default();
        self.available_update = None;
        self.update_dialog = None;
        self.pending_update_dialog_focus = false;
        cx.notify();
    }

    pub(super) fn start_update_install(&mut self, cx: &mut Context<Self>) {
        if !self.updater_service.enabled() {
            self.clear_unavailable_update(cx);
            return;
        }
        let Some(UpdateFlow::Confirming(update)) = self.update_dialog.as_ref() else {
            return;
        };
        if !shows_download_button(update.status) {
            return;
        }
        let slot = update.slot_version;
        let target = update.latest_version.clone();
        self.update_dialog = self
            .update_dialog
            .take()
            .and_then(UpdateFlow::start_download);
        self.updates.selected = None;
        cx.notify();

        let service = self.updater_service.clone();
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let install = self.env.tokio.spawn(async move {
            service
                .install_and_upgrade(slot, &Progress(tx), &Installer)
                .await
        });
        let config = self.env.config.clone();
        let runtime = self.env.tokio.clone();
        cx.spawn(async move |view, cx| {
            while let Some(event) = rx.recv().await {
                let _ = view.update(cx, |v, cx| {
                    let Some(flow) = &mut v.update_dialog else {
                        return;
                    };
                    match event {
                        UpdateProgress::DownloadProgress { received, total } => {
                            flow.apply_progress(received, total)
                        }
                        UpdateProgress::DownloadComplete => flow.mark_downloaded(),
                    }
                    cx.notify();
                });
            }
            let failure = match install.await {
                Ok(Ok(())) => None,
                Ok(Err(err)) => Some(install_problem(err)),
                Err(err) => {
                    log::error!(gui_toast=false; "ALCOM installation stopped: {err}");
                    Some(InstallProblem::Installation)
                }
            };
            if let Some(problem) = failure {
                let _ = view.update(cx, |v, cx| v.install_failed(problem, cx));
                return;
            }
            let _ = view.update(cx, |v, cx| {
                if let Some(flow) = &mut v.update_dialog {
                    flow.mark_installed();
                }
                v.available_update = None;
                cx.notify();
            });
            // A failed preference write must not strand a completed install.
            let saved = runtime
                .spawn(async move {
                    let mut cfg = config.load_mut().await?;
                    cfg.gpui.pending_update_version = Some(target);
                    cfg.save().await
                })
                .await;
            if !matches!(saved, Ok(Ok(()))) {
                log::warn!(gui_toast=false; "Could not save installed ALCOM version: {saved:?}");
            }
            cx.update(|app| {
                // The executable inside an AppImage is a temporary mount.
                #[cfg(target_os = "linux")]
                if let Some(path) = UpdaterService::production_executable_path() {
                    app.set_restart_path(path);
                }
                app.restart();
            });
        })
        .detach();
    }

    fn install_failed(&mut self, problem: InstallProblem, cx: &mut Context<Self>) {
        let Some(update) = self
            .update_dialog
            .as_ref()
            .and_then(UpdateFlow::update)
            .cloned()
        else {
            return;
        };
        self.show_update(UpdateFlow::InstallFailed { update, problem }, cx);
    }
}

fn install_problem(error: InstallError) -> InstallProblem {
    // Show one actionable message in the modal. Keep the diagnostic detail
    // in the existing log, out of the global toast stack.
    log::error!(gui_toast=false; "ALCOM update failed: {error:?}");
    match error {
        InstallError::Disabled | InstallError::NoUpdateResponse | InstallError::VersionMismatch => {
            InstallProblem::Expired
        }
        InstallError::Updater(Error::Network(_) | Error::Reqwest(_)) => InstallProblem::Interrupted,
        InstallError::Updater(
            Error::Signature(_) | Error::SignatureUtf8(_) | Error::InvalidBase64(_),
        ) => InstallProblem::Verification,
        InstallError::Updater(_) => InstallProblem::Installation,
    }
}

struct Progress(tokio::sync::mpsc::UnboundedSender<UpdateProgress>);

impl UpdateProgressSink for Progress {
    fn on_progress(&self, progress: UpdateProgress) {
        let _ = self.0.send(progress);
    }
}
