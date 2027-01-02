// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::manage::{
    changes::{ChangeKind, PackageChangeDisplay},
    view::ConfirmChanges,
};

impl ProjectsView {
    pub(in crate::projects_view) fn package_review(
        &mut self,
        c: Palette,
        s: Size,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let m = self.manage.as_mut()?;
        if m.missing_dependencies.is_none()
            && m.confirm.is_none()
            && m.op.is_none()
            && !m.workspace.review.empty
        {
            m.workspace.review_focus = None;
            return None;
        }
        let focus = m
            .workspace
            .review_focus
            .get_or_insert_with(|| {
                let focus = cx.focus_handle();
                focus.focus(window, cx);
                focus
            })
            .clone();
        let shade = div()
            .id("package-review-overlay")
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x050716aa))
            .text_size(px(14.))
            .line_height(px(19.))
            .text_color(c.text)
            .focus_scope(&focus)
            .role(gpui::Role::Dialog)
            .on_key_down(cx.listener(|this, e: &gpui::KeyDownEvent, _, cx| {
                if e.keystroke.key == "tab" {
                    return;
                }
                if e.keystroke.key == "escape"
                    && let Some(m) = this.manage.as_mut()
                {
                    m.dismiss_review(cx);
                }
                cx.stop_propagation();
            }));
        let m = self.manage.as_ref().unwrap();
        let state = &m.workspace.review;
        let size = window.viewport_size();
        let width = f32::from(size.width).min(493.) - 28.;
        let padding = if s.compact || width < 430. { 20. } else { 34. };
        let panel = div()
            .flex()
            .flex_col()
            .w(px(width))
            .max_h(size.height - px(28.))
            .rounded(px(17.))
            .bg(c.card)
            .border_1()
            .border_color(c.border)
            .shadow_lg()
            .overflow_hidden();
        if let Some(missing) = &m.missing_dependencies {
            let title = c.language.ui("packages.missing_dependencies");
            let description = c.language.ui("packages.missing_versions");
            let content = div()
                .id("missing-dependencies")
                .min_h_0()
                .overflow_y_scroll()
                .max_h((size.height - px(120.)).max(px(30.)))
                .px(px(padding))
                .pt(px(22.))
                .pb(px(14.))
                .child(
                    line()
                        .gap(px(9.))
                        .child(
                            div()
                                .min_w_0()
                                .text_size(px(18.))
                                .line_height(px(24.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(title),
                        )
                        .child(badge(c.sub, missing.len().to_string())),
                )
                .child(
                    div()
                        .id("missing-versions")
                        .my(px(12.))
                        .text_color(c.sub)
                        .static_text(description),
                )
                .children(missing.iter().enumerate().map(|(i, (name, version))| {
                    line()
                        .id(("missing-package", i))
                        .role(gpui::Role::Label)
                        // Orca skips standalone labels shorter than three words.
                        .aria_value(format!(
                            "{} {name} {version}",
                            c.language.ui("common.package")
                        ))
                        .debug_selector(move || format!("missing-package-{i}"))
                        .justify_between()
                        .flex_wrap()
                        .gap_x(px(8.))
                        .py(px(7.))
                        .border_t_1()
                        .border_color(c.border)
                        .child(div().max_w_full().child(name.clone()))
                        .child(version_chip(c, version.clone()).max_w_full())
                }));
            let catalog = c
                .button(
                    "missing-dependencies-catalog",
                    "VPM Catalog",
                    Some(Icon::ExternalLink),
                    Tone::Active,
                    s.control,
                )
                .debug_selector(|| "missing-dependencies-catalog".into())
                .on_click(|_, _, _| {
                    if let Err(err) = alcom_core::os::open_that("https://vpm-catalog.vercel.app/") {
                        log::error!("Could not open VPM Catalog: {err}");
                    }
                });
            let close = c
                .button(
                    "close-missing-dependencies",
                    self.tr("general:button:close"),
                    None,
                    Tone::Solid,
                    s.control,
                )
                .debug_selector(|| "close-missing-dependencies".into())
                .on_click(cx.listener(|this, _, _, cx| {
                    if let Some(m) = this.manage.as_mut() {
                        m.dismiss_review(cx);
                    }
                }));
            let footer = review_footer(c, padding)
                .justify_between()
                .child(catalog)
                .child(close);
            return Some(
                shade
                    .aria_label(title)
                    .child(panel.child(content).child(footer)),
            );
        }
        let cancel = c
            .button(
                "cancel-package-review",
                c.language.ui("common.cancel"),
                None,
                Tone::Outline,
                s.control,
            )
            .on_click(cx.listener(|this, _, _, cx| {
                if let Some(m) = this.manage.as_mut() {
                    m.dismiss_review(cx)
                }
            }));
        if let Some(op) = &m.op
            && !matches!(op.phase, OpPhase::Confirming)
        {
            let fallback = match op.phase {
                OpPhase::CreatingChanges(_) => c.language.ui("packages.resolving_package_changes"),
                OpPhase::BackingUp { .. } => c.language.ui("packages.creating_backup"),
                OpPhase::Applying(_) => c.language.ui("packages.applying"),
                OpPhase::Confirming => unreachable!(),
            };
            return Some(
                shade.aria_label(fallback).child(
                    panel
                        .p(px(24.))
                        .gap(px(14.))
                        .child(
                            line()
                                .gap(px(12.))
                                .text_size(px(16.))
                                .line_height(px(23.))
                                .child(mark(Icon::LoaderCircle, 22., c.accent))
                                .child(div().flex_1().min_w_0().child(
                                    op.progress.clone().unwrap_or_else(|| fallback.to_string()),
                                )),
                        )
                        .when(!matches!(op.phase, OpPhase::Applying(_)), |panel| {
                            panel.child(line().justify_end().child(cancel))
                        }),
                ),
            );
        }
        let confirm = m.confirm.as_ref();
        let count = confirm.map_or(0, |p| p.changes.package_changes.len());
        let shade = shade.aria_label(c.language.ui("packages.review_package_changes"));
        let mut summary = c.language.quantity("packages.changes", count);
        if state.selected > 0 {
            summary = c.language.message(
                "packages.selection_summary",
                Values::new()
                    .var("selected", state.selected.to_string())
                    .var("summary", summary.to_string()),
            );
        }
        let mut content = div()
            .id("package-review-content")
            .min_h_0()
            .overflow_y_scroll()
            .scroll_controls(&self.library.navigation.dialog_scroll)
            .max_h((size.height - px(110.)).max(px(30.)))
            .px(px(padding))
            .pt(px(24.))
            .pb(px(22.))
            .child(
                line()
                    .justify_between()
                    .mb(px(20.))
                    .child(
                        div()
                            .text_size(px(if width < 410. { 17. } else { 20. }))
                            .line_height(px(26.))
                            .font_weight(FontWeight::BOLD)
                            .child(c.language.ui("packages.review_package_changes")),
                    )
                    .child(
                        c.button("close-package-review", "", Some(Icon::X), Tone::Bare, 28.)
                            .aria_label(c.language.ui("packages.close_review"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(m) = this.manage.as_mut() {
                                    m.dismiss_review(cx)
                                }
                            })),
                    ),
            )
            .child(
                line()
                    .gap(px(12.))
                    .mb(px(16.))
                    .when_some(self.managed_project(), |d, p| {
                        d.child(self.artwork(p, 42., false).w(px(52.)).rounded(px(8.)))
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_size(px(15.))
                                    .child(self.managed_name()),
                            )
                            .child(
                                div()
                                    .id("package-change-count")
                                    .text_color(c.sub)
                                    .text_size(px(13.))
                                    .static_text(summary),
                            ),
                    ),
            );
        let betas = state.betas;
        let skip = state.skip_major;
        if let Some(plans) = &state.plans {
            if plans.has_beta() {
                let mut choice = line()
                    .w_full()
                    .h(px(42.))
                    .bg(c.field)
                    .rounded(px(9.))
                    .border_1()
                    .border_color(c.border)
                    .p(px(3.))
                    .mb(px(10.));
                for (beta, label, icon) in [
                    (
                        false,
                        c.language.ui("packages.stable_only"),
                        Icon::ShieldCheck,
                    ),
                    (
                        true,
                        c.language.ui("packages.include_betas"),
                        Icon::FlaskConical,
                    ),
                ] {
                    choice = choice.child(
                        c.button(
                            ("package-channel", usize::from(beta)),
                            label,
                            Some(icon),
                            if betas == beta {
                                Tone::Active
                            } else {
                                Tone::Bare
                            },
                            34.,
                        )
                        .flex_1()
                        .px(px(4.))
                        .text_size(px(13.))
                        .aria_toggled((betas == beta).into())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if betas != beta
                                && let Some(m) = this.manage.as_mut()
                            {
                                m.replan(beta, skip, cx)
                            }
                        })),
                    );
                }
                content = content.child(choice);
            }
            if plans.has_major() {
                content = content.child(
                    line()
                        .id("skip-package-major")
                        .control(c.language.ui("packages.skip_major_upgrades"), c)
                        .role(gpui::Role::CheckBox)
                        .aria_toggled(skip.into())
                        .h(px(25.))
                        .gap(px(10.))
                        .mb(px(10.))
                        .cursor_pointer()
                        .text_size(px(13.))
                        .font_weight(FontWeight::MEDIUM)
                        .child(check(c, skip, false))
                        .child(c.language.ui("packages.skip_major_upgrades"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(m) = this.manage.as_mut() {
                                m.replan(betas, !skip, cx)
                            }
                        })),
                );
            }
        }
        let mut apply = false;
        let mut backup = false;
        if let Some(plan) = confirm {
            let mut rows = plan
                .grouped
                .iter()
                .flat_map(|(_, items)| items)
                .collect::<Vec<_>>();
            let order = m
                .rows
                .iter()
                .enumerate()
                .map(|(i, row)| (row.id.as_str(), i))
                .collect::<std::collections::HashMap<_, _>>();
            rows.sort_by_key(|row| {
                order
                    .get(row.package_id.as_str())
                    .copied()
                    .unwrap_or(usize::MAX)
            });
            let mut list = div().border_b_1().border_color(c.border);
            for row in rows {
                list = list.child(change_row(row, m, c));
            }
            content = content.child(list);
            let warnings = review_warnings(plan, c.language);
            if !warnings.is_empty() {
                content =
                    content.child(
                        div()
                            .mt(px(12.))
                            .rounded(px(9.))
                            .bg(c.warning.opacity(0.09))
                            .p(px(14.))
                            .text_color(c.warning)
                            .flex()
                            .flex_col()
                            .gap(px(6.))
                            .children(warnings.into_iter().enumerate().map(|(i, text)| {
                                div().id(("package-warning", i)).static_text(text)
                            })),
                    );
            }
            let files = &plan.changes.remove_legacy_files;
            let folders = &plan.changes.remove_legacy_folders;
            let changes = count > 0 || !files.is_empty() || !folders.is_empty();
            if !files.is_empty() || !folders.is_empty() {
                content = content.child(
                    div()
                        .mt(px(12.))
                        .child(c.language.ui("packages.legacy_files_and_folders_to_remove"))
                        .children(
                            files
                                .iter()
                                .chain(folders)
                                .map(|path| div().text_color(c.sub).child(path.clone())),
                        ),
                );
            }
            if changes {
                apply = plan.accepts_clicks();
                backup = state.backup.unwrap_or(plan.needs_check);
                let directory = m.workspace.backup_path.clone().unwrap_or_else(|| {
                    c.language
                        .ui("packages.configured_backup_folder")
                        .to_string()
                });
                content = content.child(
                    line()
                        .id("backup-before-package-changes")
                        .control(c.language.ui("packages.back_up_before_applying"), c)
                        .role(gpui::Role::CheckBox)
                        .aria_toggled(backup.into())
                        .mt(px(16.))
                        .gap(px(11.))
                        .cursor_pointer()
                        .child(check(c, backup, false))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(c.language.ui("packages.back_up_before_applying"))
                                .child(
                                    div()
                                        .truncate()
                                        .text_size(px(12.))
                                        .text_color(c.sub)
                                        .child(directory),
                                ),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(m) = this.manage.as_mut() {
                                m.workspace.review.backup = Some(!backup);
                                cx.notify();
                            }
                        })),
                );
            } else {
                content = content.child(
                    div()
                        .text_color(c.sub)
                        .mt(px(12.))
                        .child(c.language.ui("packages.no_package_changes_needed")),
                );
            }
        } else if state.empty {
            let message = if skip {
                c.language.ui("packages.no_minor_upgrades")
            } else {
                c.language
                    .ui("packages.no_stable_updates_available_try_including")
            };
            content = content.child(div().text_color(c.sub).mt(px(8.)).child(message));
        }
        if skip && state.plans.as_ref().is_some_and(|p| p.sdk_breaking(betas)) {
            content = content.child(
                div()
                    .mt(px(8.))
                    .text_color(c.sub)
                    .text_size(px(13.))
                    .child(c.language.ui("packages.sdk_version_hint")),
            );
        }
        let footer = review_footer(c, padding).justify_end().child(cancel).child(
            c.button(
                "apply-package-changes",
                c.language.ui("packages.apply_changes"),
                None,
                Tone::Primary,
                s.control,
            )
            .when(!apply, |b| b.opacity(0.45).unavailable(c.language))
            .when(apply, |b| {
                b.on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(m) = this.manage.as_mut() {
                        m.apply_with_backup(backup, cx);
                    }
                }))
            }),
        );
        let top = if size.height > px(830.) {
            px(70.)
        } else {
            px(14.)
        };
        Some(
            shade.items_start().pt(top).child(
                panel
                    .max_h(size.height - top - px(14.))
                    .child(content)
                    .child(footer),
            ),
        )
    }
}

fn review_footer(c: Palette, padding: f32) -> Div {
    line()
        .w_full()
        .gap(px(10.))
        .flex_shrink_0()
        .bg(c.field)
        .rounded_b(px(16.))
        .border_t_1()
        .border_color(c.border)
        .py(px(16.))
        .px(px(padding))
}

fn version_chip(c: Palette, version: String) -> Div {
    div()
        .px(px(7.))
        .py(px(2.))
        .bg(c.soft)
        .rounded(px(5.))
        .text_size(px(12.))
        .font_family("monospace")
        .child(version)
}

fn change_row(row: &PackageChangeDisplay, m: &ManageScreen, c: Palette) -> Stateful<Div> {
    use ChangeKind::*;
    let (action, version) = match &row.kind {
        UpgradeMajor {
            version,
            previous_version,
        }
        | Upgrade {
            version,
            previous_version,
        }
        | Downgrade {
            version,
            previous_version,
        } => {
            let action = if matches!(row.kind, Downgrade { .. }) {
                c.language.ui("common.downgrade")
            } else {
                c.language.ui("common.upgrade")
            };
            (
                action,
                format!(
                    "{} → {}",
                    to_version_string(previous_version),
                    to_version_string(version)
                ),
            )
        }
        Reinstall { version } => (
            c.language.ui("common.reinstall"),
            to_version_string(version),
        ),
        InstallNew { version } => (
            c.language.ui("common.install"),
            format!("— → {}", to_version_string(version)),
        ),
        UninstallRequested | UninstallLegacy | UninstallUnused => {
            let prev = m
                .rows
                .iter()
                .find(|r| r.id == row.package_id)
                .and_then(|r| r.installed.as_ref());
            let label = match row.kind {
                UninstallLegacy => c.language.ui("packages.remove_legacy_package"),
                UninstallUnused => c.language.ui("packages.remove_unused_package"),
                _ => c.language.ui("common.remove"),
            };
            (
                label,
                prev.map(|p| format!("{} → —", to_version_string(&p.version)))
                    .unwrap_or_default(),
            )
        }
    };
    line()
        .id(SharedString::from(row.package_id.clone()))
        .role(gpui::Role::ListItem)
        .aria_label(format!("{action} {} {version}", row.display_name))
        .border_t_1()
        .border_color(c.border)
        .py(px(11.))
        .gap(px(8.))
        .justify_between()
        .child(
            div()
                .min_w_0()
                .flex_1()
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(row.display_name.clone()),
                )
                .child(
                    line()
                        .flex_wrap()
                        .text_size(px(12.5))
                        .text_color(c.sub)
                        .child(action)
                        .when(matches!(row.kind, UpgradeMajor { .. }), |d| {
                            d.child(
                                div()
                                    .text_color(c.warning)
                                    .child(c.language.ui("packages.major_version")),
                            )
                        }),
                ),
        )
        .child(version_chip(c, version).max_w(gpui::relative(0.5)))
}

fn review_warnings(plan: &ConfirmChanges, lang: Language) -> Vec<String> {
    let mut warnings = Vec::new();
    if plan.prerelease {
        warnings.push(
            lang.ui("packages.prerelease_versions_may_be_unstable")
                .into(),
        );
    }
    if plan.breaking {
        warnings.push(
            lang.ui("packages.major_version_changes_may_affect_compatibility")
                .into(),
        );
    }
    for (id, conflict) in &plan.changes.conflicts {
        if conflict.unity_conflict {
            warnings.push(lang.message(
                "packages.unity_incompatible",
                Values::new().var("id", id.to_string()),
            ));
        }
        if !conflict.packages.is_empty() {
            warnings.push(
                lang.message(
                    "packages.conflicts",
                    Values::new()
                        .var("id", id.to_string())
                        .var("packages", conflict.packages.join(", ")),
                ),
            );
        }
        if !conflict.unlocked_names.is_empty() {
            warnings.push(
                lang.message(
                    "packages.remove_folders",
                    Values::new()
                        .var("id", id.to_string())
                        .var("folders", conflict.unlocked_names.join(", ")),
                ),
            );
        }
    }
    for (id, v) in &plan.changes.skipped_missing {
        warnings.push(
            lang.message(
                "packages.unavailable_version",
                Values::new()
                    .var("id", id.to_string())
                    .var("v", v.to_string()),
            ),
        );
    }
    warnings.extend(plan.missing_after_removal.iter().cloned());
    warnings
}
