// SPDX-License-Identifier: MPL-2.0

//! Startup, single-instance forwarding, platform opens and file drops all
//! enter the same review flows. Only the user can start a download or import.

use super::*;
use crate::deep_links::Request;
use crate::packages::sources::descriptor;

#[cfg(test)]
mod tests;

impl ProjectsView {
    pub fn deliver_cli_args(&mut self, cx: &mut Context<Self>, args: Vec<String>) {
        if !args.is_empty() {
            self.enqueue_imports(cli::classify_args(&args), cx);
        }
    }

    pub(in crate::projects_view) fn drop_import_files(
        &mut self,
        files: &gpui::ExternalPaths,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.enqueue_imports(
            files.paths().iter().cloned().filter_map(cli::file_input),
            cx,
        );
    }

    fn enqueue_imports(
        &mut self,
        inputs: impl IntoIterator<Item = alcom_core::deep_link::DeepLinkInput>,
        cx: &mut Context<Self>,
    ) {
        if !self.incoming.push_batch(inputs) {
            self.push_toast(
                ToastKind::Error,
                self.language.ui("links.unsupported_link"),
                cx,
            );
        }
        cx.notify();
    }

    // Navigation clears transient state. Wait for edits and active operations
    // to finish, including the gap between submitting a dialog and saving it.
    fn import_blocked(&self) -> bool {
        self.setup.is_some()
            || self.dialog.is_some()
            || self.template_modal_open()
            || self.mismatch_open == Some(true)
            || self.update_dialog.is_some()
            || self.library.editor_dialog.is_some()
            || self.unity_flow.is_some()
            || self.manage.as_ref().is_some_and(|m| {
                m.op.is_some()
                    || m.migration.is_some()
                    || m.confirm.is_some()
                    || m.missing_dependencies.is_some()
                    || m.prerelease_confirm
            })
            || self.settings.as_ref().is_some_and(|s| s.dialog.is_some())
            || self.library.preferences.blocks_navigation()
            || self.packages.as_ref().is_some_and(|s| {
                s.dialog().is_some()
                    || s.sources.export
                    || s.local_dialog_open()
                    || s.repository_busy()
                    || s.local_busy()
                    || s.template_busy()
            })
    }

    pub(in crate::projects_view) fn process_incoming(&mut self, cx: &mut Context<Self>) {
        if self.incoming.len() == 0 || self.import_blocked() {
            return;
        }
        while let Some(next) = self.incoming.next() {
            match next {
                Request::Repository(url) => match descriptor(self.language, url.as_str(), &[]) {
                    Ok(repo) => {
                        self.open_resource(PackagesTab::Repositories, cx);
                        self.packages
                            .as_mut()
                            .unwrap()
                            .open_incoming_repository(repo, url.scheme());
                    }
                    Err(error) => {
                        self.push_toast(
                            ToastKind::Error,
                            self.language.message(
                                "links.bad_link",
                                crate::i18n::Values::new().var("error", (error).to_string()),
                            ),
                            cx,
                        );
                        continue;
                    }
                },
                Request::Repositories(paths) => {
                    self.open_resource(PackagesTab::Repositories, cx);
                    self.packages.as_mut().unwrap().read_repository_files(paths);
                }
                Request::Templates(paths) => {
                    self.open_resource(PackagesTab::Templates, cx);
                    self.queue_template_import(paths, cx);
                }
            }
            break;
        }
    }
}
