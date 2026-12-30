// SPDX-License-Identifier: MPL-2.0

//! The sidebar asks whether *any* editor is installed. Unlike a project
//! launch or a migration, this never requires an exact version or starts Unity.

use super::*;
use alcom_core::operations::settings::get_settings;
use resources::{ResourceDialog, column, line};
use style::{Tone, mark};
use vrc_get_vpm::{
    VRCHAT_RECOMMENDED_6000_0_UNITY as EDITOR, VRCHAT_RECOMMENDED_6000_0_UNITY_HUB_LINK as INSTALL,
};

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Check {
    Detecting,
    Ready,
    Checking,
    StillMissing,
    Failed,
}

pub(in crate::projects_view) struct EditorDialog {
    focus: FocusHandle,
    previous: Option<FocusHandle>,
    hub: Option<bool>,
    check: Check,
    // Closing drops the callback, but lets other callers finish the shared scan.
    work: Option<gpui::Task<()>>,
}

impl ProjectsView {
    /// Subscribe once, before the startup scan. No warning until the first
    /// completed discovery and a successful read of the installed editors.
    pub(crate) fn watch_editor_installations(&self, cx: &mut Context<Self>) {
        let mut changes = self.env.unity_hub_update.installation_changes();
        let runtime = self.env.tokio.clone();
        let io = self.env.io.clone();
        cx.spawn(async move |view, cx| {
            while changes.changed().await.is_ok() {
                let io = io.clone();
                let result = runtime
                    .spawn(async move { get_unity_versions(&io).await })
                    .await;
                // A later scan or a manual edit supersedes this read.
                if changes.has_changed().unwrap_or(false) {
                    continue;
                }
                let paths = match result {
                    Ok(Ok(versions)) => versions.unity_paths,
                    Ok(Err(error)) => {
                        log::warn!("Couldn't read Unity installations: {error:?}");
                        continue;
                    }
                    Err(_) => break,
                };
                if view
                    .update(cx, |v, cx| v.apply_editor_list(paths, cx))
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }

    fn apply_editor_list(&mut self, paths: Vec<(String, String, bool)>, cx: &mut Context<Self>) {
        self.library.editor_missing = paths.is_empty();
        if let Some(data) = self.settings_form_mut().and_then(|s| s.load.data_mut()) {
            data.unity_paths = paths;
        }
        if !self.library.editor_missing && self.library.editor_dialog.take().is_some() {
            self.push_toast(ToastKind::Success, self.tr("sidebar:toast:unity found"), cx);
        }
        cx.notify();
    }

    pub(super) fn open_editor_dialog(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.library.editor_missing || self.library.editor_dialog.is_some() {
            return;
        }
        let previous = if self.library.menu.is_none() {
            w.focused(cx)
        } else {
            None
        };
        self.library.menu = None;
        let focus = cx.focus_handle();
        focus.focus(w, cx);
        self.library.editor_dialog = Some(EditorDialog {
            focus,
            previous,
            hub: None,
            check: Check::Detecting,
            work: None,
        });
        self.check_editors(false, cx);
    }

    fn dismiss_editor_dialog(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(previous) = self.library.editor_dialog.take().and_then(|d| d.previous) {
            previous.focus(w, cx);
        } else {
            w.blur(cx);
        }
        cx.notify();
    }

    fn check_editors(&mut self, refresh: bool, cx: &mut Context<Self>) {
        let Some(dialog) = &mut self.library.editor_dialog else {
            return;
        };
        if dialog.work.is_some() {
            return;
        }
        if refresh {
            dialog.check = Check::Checking;
        }
        let env = self.env.clone();
        let job = self.env.tokio.spawn(async move {
            // Just opening the dialog must not launch a Hub process. A check
            // joins any scan in progress and also re-detects Hub itself.
            let scan = if refresh {
                env.unity_hub_update
                    .update(&env.settings, &env.config, &env.io)
                    .await
                    .err()
            } else {
                None
            };
            let settings = get_settings(&env.settings, &env.config, &env.io).await?;
            Ok::<_, RustError>((settings, scan))
        });
        dialog.work = Some(cx.spawn(async move |view, cx| {
            let result = job.await.map_err(RustError::unrecoverable).and_then(|r| r);
            let _ = view.update(cx, |v, cx| {
                let Some(dialog) = &mut v.library.editor_dialog else {
                    return;
                };
                dialog.work = None;
                match result {
                    Ok((settings, error)) => {
                        dialog.hub = Some(!settings.unity_hub.is_empty());
                        dialog.check = if let Some(error) = error {
                            log::warn!("Could not refresh Unity installations: {error}");
                            Check::Failed
                        } else if refresh {
                            Check::StillMissing
                        } else {
                            Check::Ready
                        };
                        if let Some(d) = v.settings_form_mut().and_then(|s| s.load.data_mut()) {
                            d.unity_hub = settings.unity_hub;
                        }
                        v.apply_editor_list(settings.unity_paths, cx);
                    }
                    Err(error) => {
                        dialog.check = Check::Failed;
                        v.push_thrown_error(error, cx);
                        cx.notify();
                    }
                }
            });
        }));
        cx.notify();
    }

    pub(in crate::projects_view) fn editor_install_dialog(
        &self,
        c: Palette,
        s: Size,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let dialog = self.library.editor_dialog.as_ref()?;
        if self.update_dialog.is_none() && !dialog.focus.contains_focused(w, cx) {
            dialog.focus.focus(w, cx);
        }
        let narrow = w.viewport_size().width < px(490.);
        let busy = matches!(dialog.check, Check::Checking | Check::Detecting);
        let status = match dialog.check {
            Check::Detecting => "Looking for Unity Hub…",
            Check::Ready => {
                "ALCOM couldn’t find a Unity editor. Install one in Unity Hub, then check again here."
            }
            Check::Checking => "Looking for installed Unity editors…",
            Check::StillMissing => {
                "No editor found yet. Wait for Unity Hub to finish installing, then check again."
            }
            Check::Failed => {
                "Couldn’t check for editors. Review your Unity settings and try again."
            }
        };
        let mut body = column()
            .gap(px(15.))
            .text_color(c.sub)
            .line_height(px(21.))
            .child(
                div()
                    .when(
                        matches!(dialog.check, Check::StillMissing | Check::Failed),
                        |d| d.text_color(c.warning),
                    )
                    .child(status),
            );
        if dialog.hub == Some(false) {
            let download = c
                .button(
                    "download-hub",
                    "Download Hub",
                    Some(Icon::ExternalLink),
                    Tone::Solid,
                    s.control,
                )
                .debug_selector(|| "download-hub".into())
                .map(|b| action(b, c))
                .on_click(cx.listener(|v, _, _, cx| {
                    let url = v.tr("setup:unity-hub:unity hub link");
                    if let Err(error) = crate::setup::open_download_url(&url) {
                        v.push_thrown_error(error, cx);
                    }
                }));
            body = body.child(install_row(
                c,
                narrow,
                Icon::CircleAlert,
                "Unity Hub not found".into(),
                "Install Hub first.",
                download,
            ));
        }
        let open = c
            .button(
                "open-unity-hub",
                self.tr("projects:dialog:open unity hub"),
                Some(Icon::ExternalLink),
                Tone::Solid,
                s.control,
            )
            .debug_selector(|| "open-unity-hub".into())
            .map(|b| action(b, c))
            .on_click(cx.listener(|v, _, _, cx| {
                if let Err(error) = alcom_core::os::open_that(INSTALL) {
                    v.push_thrown_error(error.into(), cx);
                }
            }));
        body = body.child(install_row(
            c,
            narrow,
            Icon::Box,
            format!("Unity {EDITOR}"),
            "Recommended for VRChat",
            open,
        ));

        body = body.child(
            line()
                .flex_wrap()
                .gap(px(4.))
                .text_size(px(13.))
                .child("Already installed?")
                .child(
                    line()
                        .id("editor-settings")
                        .debug_selector(|| "editor-settings".into())
                        .map(|b| action(b, c))
                        .text_color(c.accent)
                        .font_weight(FontWeight::SEMIBOLD)
                        .cursor_pointer()
                        .child("Add it in Settings")
                        .on_click(cx.listener(|v, _, w, cx| {
                            v.dismiss_editor_dialog(w, cx);
                            v.open_editor_settings(cx);
                        })),
                ),
        );

        let check = c
            .button(
                "check-editors",
                if busy {
                    "Checking…"
                } else {
                    "Check installation"
                },
                None,
                Tone::Primary,
                s.control,
            )
            .debug_selector(|| "check-editors".into())
            .when(busy, |b| b.opacity(0.55).cursor_default())
            .when(!busy, |b| {
                action(b, c).on_click(cx.listener(|v, _, _, cx| v.check_editors(true, cx)))
            });
        let modal = ResourceDialog {
            title: "Install Unity",
            focus: dialog.focus.clone(),
            width: 514.,
            locked: false,
            cancel: "Close",
            body,
            buttons: vec![check],
        };
        let shade = Self::dialog_surface(modal, c, s, w, cx, Self::dismiss_editor_dialog)?;
        Some(shade.on_key_down(|event, w, cx| {
            if event.keystroke.key == "tab" {
                cx.stop_propagation();
                if event.keystroke.modifiers.shift {
                    w.focus_prev(cx);
                } else {
                    w.focus_next(cx);
                }
            }
        }))
    }
}

fn action(button: Stateful<Div>, c: Palette) -> Stateful<Div> {
    button
        .focusable()
        .tab_stop(true)
        .focus_visible(move |d| d.border_1().border_color(c.accent))
}

fn install_row(
    c: Palette,
    narrow: bool,
    icon: Icon,
    title: String,
    detail: &'static str,
    action: Stateful<Div>,
) -> Div {
    let color = if matches!(icon, Icon::CircleAlert) {
        c.warning
    } else {
        c.accent
    };
    let label = line().gap(px(10.)).child(mark(icon, 21., color)).child(
        column()
            .flex_1()
            .child(
                div()
                    .text_color(c.text)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(div().text_size(px(12.5)).child(detail)),
    );
    let row = if narrow {
        column().child(label).child(action.w_full())
    } else {
        line().child(label.flex_1()).child(action.flex_shrink_0())
    };
    row.gap(px(12.))
        .p(px(13.))
        .rounded(px(10.))
        .border_1()
        .border_color(c.border)
        .bg(c.field)
}
