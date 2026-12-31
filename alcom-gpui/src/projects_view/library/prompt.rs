// SPDX-License-Identifier: MPL-2.0

//! Project prompts share the resource dialog surface. The existing project
//! and migration state machines own all operations and cancellation.
mod legacy_migration;
mod libxml2;
mod migration;
mod projects;
mod rosetta;
#[cfg(test)]
mod tests;
mod unity;

use super::*;
use crate::manage::migration_flow::MigrationPhase;
use resources::{ResourceDialog, column, line};
use style::{Tone, check, mark};

#[derive(Clone, Copy)]
struct Prompt {
    c: Palette,
    s: Size,
}

impl Prompt {
    fn button(self, id: &'static str, label: &'static str, tone: Tone) -> Stateful<Div> {
        self.c
            .button(id, label, None, tone, self.s.control)
            .debug_selector(move || id.into())
            .flex_shrink_0()
    }

    fn body(self) -> Div {
        column()
            .gap(px(14.))
            .line_height(px(21.))
            .text_color(self.c.sub)
    }

    fn label(self, text: impl Into<SharedString>) -> Div {
        div()
            .text_color(self.c.text)
            .font_weight(FontWeight::SEMIBOLD)
            .child(text.into())
    }

    fn warning(self, text: impl Into<SharedString>) -> Div {
        let c = self.c;
        line()
            .gap(px(10.))
            .rounded(px(9.))
            .p(px(12.))
            .bg(c.warning.opacity(0.09))
            .text_color(c.warning)
            .child(mark(Icon::TriangleAlert, 17., c.warning))
            .child(div().flex_1().min_w_0().child(text.into()))
    }

    fn path(self, label: impl Into<SharedString>, path: impl Into<SharedString>) -> Div {
        let c = self.c;
        line()
            .gap(px(11.))
            .rounded(px(10.))
            .border_1()
            .border_color(c.border)
            .p(px(12.))
            .bg(c.field)
            .child(mark(Icon::FolderOpen, 18., c.accent))
            .child(
                column()
                    .flex_1()
                    .gap(px(2.))
                    .child(self.label(label))
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(c.sub)
                            .child(path.into()),
                    ),
            )
    }

    fn choice(self, selected: bool) -> Div {
        let c = self.c;
        line()
            .gap(px(11.))
            .p(px(12.))
            .rounded(px(9.))
            .border_1()
            .border_color(if selected { c.accent } else { c.border })
            .bg(if selected { c.wash } else { c.field })
            .cursor_pointer()
            .hover(move |h| h.border_color(c.accent))
            .child(
                line()
                    .size(px(16.))
                    .flex_shrink_0()
                    .rounded_full()
                    .border_1()
                    .border_color(if selected { c.accent } else { c.dim })
                    .justify_center()
                    .when(selected, |d| {
                        d.child(div().size(px(8.)).rounded_full().bg(c.accent))
                    }),
            )
    }

    fn progress(self, done: usize, total: usize, file: &str) -> Div {
        let c = self.c;
        let fraction = (done as f32 / total.max(1) as f32).min(1.);
        column()
            .gap(px(8.))
            .child(
                div().h(px(6.)).rounded_full().bg(c.soft).child(
                    div()
                        .h_full()
                        .rounded_full()
                        .bg(c.accent)
                        .w(gpui::relative(fraction)),
                ),
            )
            .child(
                line()
                    .gap(px(10.))
                    .text_size(px(13.))
                    .child(div().flex_1().truncate().child(file.to_owned()))
                    .child(div().flex_shrink_0().child(format!("{done} / {total}"))),
            )
    }
}

impl ProjectsView {
    fn project_label(&self, path: &str) -> String {
        if let ProjectListState::Loaded(projects) = &self.state
            && let Some(project) = projects.projects().iter().find(|p| p.path() == path)
        {
            return collection::title(project).to_owned();
        }
        dialogs::name_from_path(path)
    }

    pub(in crate::projects_view) fn project_prompt(
        &mut self,
        c: Palette,
        s: Size,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let manage = self.manage.as_ref();
        let migration = manage.and_then(|m| m.migration.as_ref()).filter(|flow| {
            !matches!(
                flow.phase,
                MigrationPhase::ConfirmDeps { .. } | MigrationPhase::DependencyDialog
            )
        });
        let prerelease = manage.is_some_and(|m| m.prerelease_confirm);
        if self.dialog.is_none()
            && migration.is_none()
            && !prerelease
            && self.mismatch_open != Some(true)
        {
            return None;
        }
        let focus = self
            .library
            .prompt_focus
            .get_or_insert_with(|| cx.focus_handle())
            .clone();
        let name = match &self.dialog {
            Some(ProjectDialog::Rename(d)) => d.saving.is_none(),
            Some(ProjectDialog::Copy(d)) => d.copying.is_none(),
            _ => false,
        };
        let field = if name {
            Some(
                self.dialog_field_fh
                    .get_or_insert_with(|| cx.focus_handle())
                    .clone(),
            )
        } else {
            None
        };
        if !focus.contains_focused(w, cx)
            && !field.as_ref().is_some_and(|f| f.is_focused(w))
            && !self.launch_options_fhs.iter().any(|f| f.is_focused(w))
        {
            self.library.query_selected = false;
            field.as_ref().unwrap_or(&focus).focus(w, cx);
        }
        let p = Prompt { c, s };
        let mut modal = ResourceDialog {
            title: "",
            width: 480.,
            focus,
            body: p.body(),
            locked: false,
            cancel: c.language.ui("common.cancel"),
            buttons: Vec::new(),
        };
        match self.dialog.as_ref() {
            Some(ProjectDialog::Create(_)) => return None,
            Some(ProjectDialog::Remove(d)) => {
                p.removal(&mut modal, d, self.project_label(&d.project_path), cx)
            }
            Some(ProjectDialog::Rename(d)) => {
                modal.title = c.language.ui("common.set_display_name");
                modal.locked = d.saving.is_some();
                if modal.locked {
                    modal.body = p
                        .body()
                        .child(c.language.ui("projects.saving_display_name"));
                } else {
                    modal.body = p
                        .body()
                        .child(self.name_field(
                            p,
                            c.language.ui("common.display_name"),
                            &d.name,
                            w,
                            cx,
                        ))
                        .child(p.path(
                            c.language.ui("projects.unchanged_folder"),
                            d.project_path.clone(),
                        ));
                    modal.buttons.push(
                        p.button("reset-name", c.language.ui("common.reset"), Tone::Solid)
                            .on_click(cx.listener(|v, _, _, cx| v.rename_reset(cx))),
                    );
                    let enabled = dialogs::rename_save_enabled(&d.initial, &d.name);
                    modal.buttons.push(
                        p.button("save-name", c.language.ui("common.save"), Tone::Primary)
                            .when(!enabled, |b| b.opacity(0.45).unavailable(c.language))
                            .when(enabled, |b| {
                                b.on_click(cx.listener(|v, _, _, cx| v.rename_save(cx)))
                            }),
                    );
                }
            }
            Some(ProjectDialog::Copy(d)) => self.copy_prompt(p, &mut modal, d, w, cx),
            Some(ProjectDialog::Backup(d)) => {
                modal.title = c.language.ui("migration.creating_backup");
                modal.body = p
                    .body()
                    .child(p.path(self.project_label(&d.project_path), d.project_path.clone()))
                    .child(p.progress(
                        d.progress.proceed,
                        d.progress.total,
                        d.progress.last_proceed_line(p.c.language),
                    ));
            }
            Some(ProjectDialog::LegacyMigration(d)) => {
                self.legacy_migration_prompt(p, &mut modal, d, cx)
            }
            Some(ProjectDialog::LaunchOptions(d)) => {
                modal.title = c.language.ui("common.launch_options");
                modal.width = 620.;
                if d.saving.is_some() {
                    modal.locked = true;
                    modal.body = p
                        .body()
                        .child(c.language.ui("projects.saving_launch_options"));
                    return self.dialog_surface(modal, c, s, w, cx, Self::dismiss_project_prompt);
                }
                modal.body = p
                    .body()
                    .child(p.label(self.project_label(&d.project_path)))
                    .when_some(d.save_error, |body, message| {
                        body.child(
                            p.warning(message)
                                .id("launch-save-error")
                                .role(gpui::Role::Alert)
                                .aria_label(message)
                                .debug_selector(|| "launch-save-error".into()),
                        )
                    })
                    .child(self.launch_form(arguments::Form::Project(d), c, s, w, cx));
                let enabled = d.dialog.error_key().is_none();
                modal.buttons.push(
                    p.button("save-options", c.language.ui("common.save"), Tone::Primary)
                        .when(!enabled, |b| b.opacity(0.45).unavailable(c.language))
                        .when(enabled, |b| {
                            b.on_click(cx.listener(|v, _, _, cx| v.launch_options_save(cx)))
                        }),
                );
            }
            Some(d) => self.unity_prompt(p, &mut modal, d, cx),
            None if prerelease => p.prerelease(&mut modal, cx),
            None if migration.is_some() => {
                self.migration_prompt(p, &mut modal, migration.unwrap(), cx)
            }
            None => self.reconcile_prompt(p, &mut modal, w, cx)?,
        }
        self.dialog_surface(modal, c, s, w, cx, Self::dismiss_project_prompt)
    }

    fn dismiss_project_prompt(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        match self.dialog.as_ref() {
            Some(ProjectDialog::Create(_)) => return,
            Some(ProjectDialog::Backup(_)) => self.cancel_backup_dialog(cx),
            Some(ProjectDialog::LegacyMigration(_)) => self.dismiss_legacy_migration(cx),
            Some(ProjectDialog::LaunchOptions(_)) => self.launch_options_cancel(cx),
            Some(ProjectDialog::UnityDependency(_)) => self.unity_dependency_close(cx),
            Some(ProjectDialog::UnityInstall(_) | ProjectDialog::UnitySelector(_)) => {
                self.unity_install_close(cx)
            }
            Some(ProjectDialog::UnityAskRevision(_)) => self.unity_ask_revision_choose(false, cx),
            Some(_) => self.dialog = None,
            None => {
                if let Some(m) = &mut self.manage
                    && m.prerelease_confirm
                {
                    m.prerelease_confirm = false;
                } else if let Some(m) = &mut self.manage
                    && m.migration.is_some()
                {
                    m.cancel_migration(cx);
                } else {
                    self.check_later_mismatch(cx);
                }
            }
        }
        self.library.query_selected = false;
        w.blur(cx);
        cx.notify();
    }
}
