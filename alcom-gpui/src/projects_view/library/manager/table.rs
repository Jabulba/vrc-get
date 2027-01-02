// SPDX-License-Identifier: MPL-2.0

use super::*;
use gpui::{MouseButton, list, point};

/// The heading and the virtualized rows must make the same column choices.
/// On the smallest windows the version controls move under the package name.
#[derive(Clone, Copy)]
struct Columns {
    padding: f32,
    gap: f32,
    installed: f32,
    latest: f32,
    source: f32,
    actions: f32,
    stacked: bool,
}

impl Columns {
    fn new(s: Size, lang: Language, window: &Window) -> Self {
        let small = s.inner <= 650.;
        let tight = s.inner <= 950.;
        let padding = if small {
            10.
        } else if tight {
            13.
        } else {
            18.
        };
        let gap = if small {
            8.
        } else if tight {
            11.
        } else {
            16.
        };
        let min_actions: f32 = if s.inner < 510. {
            108.
        } else if tight {
            124.
        } else {
            136.
        };
        // The action includes the overflow menu, padding and an optional glyph.
        let text = ["common.install", "common.upgrade"]
            .into_iter()
            .map(|key| style::label_width(window, lang.ui(key), 13.))
            .fold(0f32, f32::max);
        let button = text + 12. + if small { 0. } else { 21. };
        let status = style::label_width(window, lang.ui("common.installed"), 13.)
            + if s.inner > 510. { 21. } else { 0. };
        let actions = min_actions.max(38. + button.max(status));
        let unit = (s.inner - 2. - 2. * padding - 5. * gap - 16. - actions) / 4.62;
        let (installed, latest, source) = if small {
            (76., 68., 0.)
        } else if s.inner <= 775. {
            (96., 98., 0.)
        } else if tight {
            (100., 108., 118.)
        } else {
            (unit * 0.82, unit * 0.8, unit)
        };
        Self {
            padding,
            gap,
            installed,
            latest,
            source,
            actions,
            stacked: s.inner < 510.,
        }
    }

    fn row(self) -> Div {
        line()
            .w_full()
            .flex_shrink_0()
            .px(px(self.padding))
            .gap(px(self.gap))
    }
}

fn source(row: &PackageRowInfo, lang: Language) -> String {
    let names = if row.visible_sources.is_empty() {
        &row.sources
    } else {
        &row.visible_sources
    };
    if names.is_empty() {
        return lang.ui("packages.unknown_source").to_owned();
    }
    names
        .iter()
        .map(|s| {
            if s == "User" {
                lang.ui("common.user_packages")
            } else {
                s.as_str()
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

impl ProjectsView {
    pub(in crate::projects_view::library) fn focus_package_result(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(m) = self.manage.as_mut() else {
            return;
        };
        let Some(list) = m.workspace.list.as_ref() else {
            return;
        };
        let results = Results::new(m);
        let Some(&row) = results.visible.get(index) else {
            return;
        };
        let id = m.rows[row].id.clone();
        let (_, focus) = m
            .workspace
            .keyboard_row
            .insert((id, cx.focus_handle().tab_stop(true)));
        // The end of a long list can still be unmeasured, so jump directly
        // to its bottom instead of estimating the heights of intervening rows.
        if index + 1 == results.visible.len() {
            list.scroll_to_end();
        } else {
            list.scroll_to_reveal_item(index);
        }
        focus.focus(window, cx);
        self.library.query_selected = false;
        cx.notify();
    }

    pub(super) fn package_table(
        &self,
        results: &Results,
        c: Palette,
        s: Size,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let m = self.manage.as_ref().unwrap();
        let columns = Columns::new(s, c.language, window);
        let n = results.visible.len();
        let all = results.marked == n && n > 0;
        let partial = !all && results.marked > 0;
        let heading = columns
            .row()
            .h(px(if s.compact { 37. } else { 43. }))
            .bg(c.field)
            .rounded_t(px(11.))
            .border_b_1()
            .border_color(c.border)
            .text_color(c.sub)
            .text_size(px(12.))
            .font_weight(FontWeight::SEMIBOLD)
            .child(
                div()
                    .id("select-visible-packages")
                    .control(c.language.ui("packages.select_visible_packages"), c)
                    .role(gpui::Role::CheckBox)
                    .aria_toggled(if partial {
                        gpui::Toggled::Mixed
                    } else {
                        all.into()
                    })
                    .cursor_pointer()
                    .child(check(c, all, partial))
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(m) = this.manage.as_mut() {
                            Results::new(m).mark(m, None, false);
                            cx.notify();
                        }
                    })),
            )
            .child(div().flex_1().child(c.language.ui("common.package")))
            .when(!columns.stacked, |d| {
                d.child(
                    div()
                        .w(px(columns.installed))
                        .child(c.language.ui("common.installed")),
                )
                .child(
                    div()
                        .w(px(columns.latest))
                        .child(c.language.ui("packages.latest")),
                )
            })
            .when(columns.source > 0., |d| {
                d.child(
                    div()
                        .w(px(columns.source))
                        .child(c.language.ui("common.source")),
                )
            })
            .child(div().w(px(columns.actions)));
        let table = div()
            .flex()
            .flex_col()
            .w_full()
            .min_h_0()
            .flex_1()
            .rounded_t(px(12.))
            .bg(c.card)
            .border_1()
            .border_color(c.border)
            .overflow_hidden()
            .child(heading);
        let state = m.workspace.list.as_ref().unwrap();
        if state.item_count() != n {
            state.reset(n);
        }
        if n == 0 {
            return table.child(line().flex_1().justify_center().text_color(c.sub).child(
                if !m.search.is_empty() {
                    c.language.ui("packages.no_packages_match_your_search")
                } else if m.workspace.tab == Tab::Updates {
                    c.language
                        .ui("packages.no_updates_available_with_these_filters")
                } else {
                    c.language.ui("packages.no_packages_to_show")
                },
            ));
        }
        let visible = results.visible.clone();
        let render = cx.processor(move |this, i: usize, window, cx| {
            let Some(m) = this.manage.as_ref() else {
                return div().into_any_element();
            };
            let Some(&index) = visible.get(i) else {
                return div().into_any_element();
            };
            let Some(row) = m.rows.get(index) else {
                return div().into_any_element();
            };
            package_row(m, row, columns, s, c, window, cx)
                .on_key_down(cx.listener(move |v, e: &gpui::KeyDownEvent, w, cx| {
                    if e.keystroke.modifiers.modified() {
                        return;
                    }
                    let target = match e.keystroke.key.as_str() {
                        "home" => 0,
                        "end" => n - 1,
                        "up" => i.saturating_sub(1),
                        "down" => (i + 1).min(n - 1),
                        _ => return,
                    };
                    v.focus_package_result(target, w, cx);
                    cx.stop_propagation();
                }))
                .into_any_element()
        });
        table.child(list(state.clone(), render).flex_1().min_h_0().w_full())
    }
}

fn package_row(
    m: &ManageScreen,
    row: &PackageRowInfo,
    col: Columns,
    s: Size,
    c: Palette,
    window: &Window,
    cx: &mut Context<ProjectsView>,
) -> Stateful<Div> {
    let selected = m.selected.contains(&row.id);
    let open = m.workspace.expanded.as_ref() == Some(&row.id);
    let id = row.id.clone();
    let name = line()
        .id(SharedString::from(format!("expand-{id}")))
        .control(id.clone(), c)
        .when(window.is_a11y_active(), |d| {
            d.aria_description(package_description(row, c.language))
        })
        .when_some(
            m.workspace
                .keyboard_row
                .as_ref()
                .filter(|(key, _)| key == &id),
            |d, (_, handle)| d.track_focus(handle),
        )
        .aria_expanded(open)
        .gap(px(if s.inner < 900. { 8. } else { 11. }))
        .flex_1()
        .cursor_pointer()
        .h_full()
        .when(s.inner > 650., |d| {
            d.child(style::package_glyph(&row.id, c, s.compact))
        })
        .on_click(cx.listener(move |this, _, window, cx| {
            if let Some(m) = this.manage.as_mut() {
                m.toggle_details(&id);
                if m.workspace.expanded.is_some()
                    && let Some(list) = &m.workspace.list
                    && let Some(index) = Results::new(m)
                        .visible
                        .iter()
                        .position(|&i| m.rows[i].id == id)
                {
                    let list = list.clone();
                    cx.on_next_frame(window, move |_, _, cx| {
                        if index < list.item_count() {
                            list.scroll_to_reveal_item(index);
                        }
                        cx.notify();
                    });
                }
                cx.notify();
            }
        }))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(if s.compact { 0. } else { 2. }))
                .child(
                    div()
                        .truncate()
                        .text_size(px(if s.compact { 13.5 } else { 14.5 }))
                        .text_color(if open { c.accent } else { c.text })
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(row.display_name.clone()),
                )
                .child(
                    div()
                        .truncate()
                        .text_color(c.sub)
                        .text_size(px(12.))
                        .line_height(px(16.))
                        .child(row.id.clone()),
                ),
        )
        .child(mark(
            if open {
                Icon::ChevronDown
            } else {
                Icon::ChevronRight
            },
            13.,
            if open { c.accent } else { c.dim },
        ));
    let installed = version_picker(m, row, col, c, cx);
    let latest = latest_version(row, col, c);
    let id = row.id.clone();
    let checkbox = div()
        .id(SharedString::from(format!("select-{id}")))
        .debug_selector(|| format!("select-{id}"))
        .control(
            c.language.message(
                "packages.select_package",
                Values::new().var("id", id.to_string()),
            ),
            c,
        )
        .role(gpui::Role::CheckBox)
        .aria_toggled(selected.into())
        .cursor_pointer()
        .flex_shrink_0()
        .child(check(c, selected, false))
        .on_click(cx.listener(move |this, e: &gpui::ClickEvent, _, cx| {
            if let Some(m) = this.manage.as_mut()
                && let Some(index) = m.rows.iter().position(|r| r.id == id)
            {
                Results::new(m).mark(m, Some(index), e.modifiers().shift);
                cx.notify();
            }
        }));
    let height = if col.stacked {
        85.
    } else if s.compact {
        49.
    } else if s.inner <= 950. {
        62.
    } else {
        65.35
    };
    let fields = col.row().h(px(height - 1.)).child(checkbox);
    let fields = if col.stacked {
        fields.child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .child(line().h(px(42.)).child(name))
                .child(line().gap(px(4.)).child(installed).child(latest)),
        )
    } else {
        fields.child(name).child(installed).child(latest)
    };
    let id = row.id.clone();
    div()
        .id(SharedString::from(format!("package-row-{id}")))
        .relative()
        .w_full()
        .border_b_1()
        .border_color(c.border)
        .text_color(c.sub)
        .text_size(px(13.))
        .when(!open && !selected, |d| d.hover(move |d| d.bg(c.soft)))
        .when(open || selected, |d| {
            d.bg(c.accent.opacity(0.06)).child(
                div()
                    .absolute()
                    .left_0()
                    .top_0()
                    .bottom_0()
                    .w(px(3.))
                    .bg(c.accent),
            )
        })
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
                if let Some(m) = this.manage.as_mut().filter(|m| !m.is_loading()) {
                    m.row_menu = Some((
                        id.clone(),
                        gpui::Bounds::new(
                            point(e.position.x, e.position.y),
                            gpui::size(px(0.), px(0.)),
                        ),
                    ));
                    cx.notify();
                }
            }),
        )
        .child(
            fields
                .when(col.source > 0., |d| {
                    d.child(
                        div()
                            .w(px(col.source))
                            .flex_shrink_0()
                            .truncate()
                            .child(source(row, c.language)),
                    )
                })
                .child(actions(m, row, col, s, c, cx)),
        )
        .when(open, |d| d.child(details(m, row, c, col, s)))
}

fn installed_version(row: &PackageRowInfo, lang: Language) -> String {
    row.installed
        .as_ref()
        .map(|p| to_version_string(&p.version))
        .unwrap_or_else(|| lang.ui("common.none").into())
}

fn package_description(row: &PackageRowInfo, lang: Language) -> String {
    let mut parts = Vec::new();
    if row.display_name != row.id {
        parts.push(format!("{}.", row.display_name));
    }
    parts.push(format!(
        "{} {}.",
        lang.ui("common.installed"),
        installed_version(row, lang)
    ));
    if let Some(latest) = row.latest.pkg() {
        parts.push(format!(
            "{} {}.",
            lang.ui("packages.latest"),
            to_version_string(&latest.base.version)
        ));
    }
    if let Some(warning) = package_warning(row, lang) {
        parts.push(format!("{warning}."));
    }
    parts.join(" ")
}

fn package_warning(row: &PackageRowInfo, lang: Language) -> Option<&'static str> {
    if row.installed.as_ref().is_some_and(|p| p.yanked) {
        Some(lang.ui("packages.yanked"))
    } else if row.visible_sources.is_empty() {
        Some(if row.sources.is_empty() {
            lang.ui("common.unavailable")
        } else {
            lang.ui("packages.source_off")
        })
    } else if row.latest.pkg().is_none()
        && !row
            .installed
            .as_ref()
            .is_some_and(|pkg| pkg.unity_compatible)
    {
        Some(lang.ui("packages.incompatible"))
    } else {
        None
    }
}

fn version_picker(
    m: &ManageScreen,
    row: &PackageRowInfo,
    col: Columns,
    c: Palette,
    cx: &mut Context<ProjectsView>,
) -> Div {
    let id = row.id.clone();
    let enabled =
        !m.is_loading() && (!row.unity_compatible.is_empty() || !row.unity_incompatible.is_empty());
    let label = installed_version(row, c.language);
    let probe = MenuProbe::new(format!("manage-row-version-{id}"));
    let button = line()
        .id(SharedString::from(format!("version-{id}")))
        .control(
            c.language.message(
                "packages.select_version",
                Values::new().var("id", id.to_string()),
            ),
            c,
        )
        .aria_description(label.clone())
        .when(!enabled, |d| d.unavailable(c.language))
        .h(px(27.))
        .gap(px(8.))
        .text_color(c.text)
        .font_weight(FontWeight::SEMIBOLD)
        .max_w(px(col.installed))
        .rounded(px(5.))
        .child(div().truncate().child(label))
        .when(enabled, |d| {
            d.cursor_pointer()
                .hover(move |d| d.bg(c.hover))
                .child(mark(Icon::ChevronDown, 13., c.sub))
                .on_click(probe.click(&cx.entity().downgrade(), move |m, b, cx| {
                    m.version_menu_below = b.map(|mut b| {
                        b.size.width = px(190.);
                        (id.clone(), b)
                    });
                    cx.notify();
                }))
        });
    line()
        .flex_shrink_0()
        .w(px(col.installed))
        .child(probe.wrap(button))
}

fn latest_version(row: &PackageRowInfo, col: Columns, c: Palette) -> Div {
    let upgrade = matches!(row.latest, PackageLatestInfo::Upgradable { .. });
    let mut cell = line()
        .w(px(col.latest))
        .flex_shrink_0()
        // Long translations of "Major" can crowd out even a short version.
        .flex_wrap()
        .gap_x(px(6.))
        .when(upgrade, |d| {
            d.text_color(c.accent).font_weight(FontWeight::SEMIBOLD)
        });
    if let Some(pkg) = row.latest.pkg() {
        let v = &pkg.base.version;
        let major = row
            .installed
            .as_ref()
            .is_some_and(|p| is_upgrading_majorly(&row.id, &p.version, v));
        cell = cell
            .child(div().truncate().child(to_version_string(v)))
            .when(major && upgrade && col.latest > 90., |d| {
                d.child(badge(c.warning, c.language.ui("packages.major")))
            })
            .when(row.latest.has_unity_incompatible_latest(), |d| {
                d.child(mark(Icon::CircleAlert, 14., c.warning))
            });
    } else {
        cell = cell.child("—");
    }
    cell
}

fn actions(
    m: &ManageScreen,
    row: &PackageRowInfo,
    col: Columns,
    s: Size,
    c: Palette,
    cx: &mut Context<ProjectsView>,
) -> Div {
    let id = row.id.clone();
    let installed = row.installed.is_some();
    let upgrade = matches!(row.latest, PackageLatestInfo::Upgradable { .. });
    let mut group = line()
        .flex_shrink_0()
        .w(px(col.actions))
        .justify_end()
        .gap(px(4.));
    let h = if s.compact { 28. } else { 32. };
    let width = col.actions - 38.;
    if (upgrade || !installed) && row.latest.pkg().is_some() {
        let label = if upgrade {
            c.language.ui("common.upgrade")
        } else {
            c.language.ui("common.install")
        };
        let icon = if upgrade { Icon::ArrowUp } else { Icon::Plus };
        let button = c
            .button(
                SharedString::from(format!("install-{id}")),
                label,
                (s.inner > 650.).then_some(icon),
                if upgrade { Tone::Active } else { Tone::Solid },
                h,
            )
            .w(px(width))
            .gap(px(4.))
            .px(px(4.))
            .text_size(px(13.))
            .aria_description(id.clone())
            .when(m.is_loading(), |d| d.opacity(0.5).unavailable(c.language))
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(m) = this.manage.as_mut().filter(|m| !m.is_loading())
                    && let Some(op) = m
                        .rows
                        .iter()
                        .find(|r| r.id == id)
                        .and_then(render::row_install_operation)
                {
                    m.request_operation(op, cx);
                }
            }));
        group = group.child(button);
    } else {
        let warning = package_warning(row, c.language);
        let status = warning.unwrap_or_else(|| c.language.ui("common.installed"));
        group = group.child(
            line()
                .debug_selector(|| format!("package-status-{}-{status}", row.id))
                .justify_center()
                .w(px(width))
                .gap(px(5.))
                .when(warning.is_some(), |d| d.text_color(c.warning))
                .when(warning.is_none() && s.inner > 510., |d| {
                    d.child(mark(Icon::Check, 15., c.accent))
                })
                .child(div().line_height(px(16.)).line_clamp(2).child(status)),
        );
    }
    let id = row.id.clone();
    let probe = MenuProbe::new(format!("manage-row-menu-{id}"));
    let menu = c
        .button(
            SharedString::from(format!("package-menu-{id}")),
            "",
            Some(Icon::Ellipsis),
            Tone::Bare,
            31.,
        )
        .aria_label(c.language.message(
            "packages.package_actions_label",
            Values::new().var("id", id.to_string()),
        ))
        .on_click(probe.click(&cx.entity().downgrade(), move |m, b, cx| {
            if !m.is_loading() {
                m.row_menu = b.map(|b| (id.clone(), b));
                cx.notify();
            }
        }));
    group.child(probe.wrap(menu))
}

fn details(m: &ManageScreen, row: &PackageRowInfo, c: Palette, col: Columns, s: Size) -> Div {
    let data = m.load.data().unwrap();
    let installed = data
        .details
        .installed_packages
        .iter()
        .find(|(id, _)| *id == row.id)
        .map(|(_, p)| p);
    let target = row.latest.pkg().map(|p| &p.base).or(installed);
    let required_by = data
        .details
        .installed_packages
        .iter()
        .filter(|(_, p)| p.vpm_dependencies.contains(&row.id))
        .map(|(id, p)| p.display_name.as_ref().unwrap_or(id).clone())
        .collect::<Vec<_>>();
    let mut links = line().flex_wrap().gap(px(18.));
    for (name, url) in [
        (c.language.ui("packages.changelog"), &row.changelog_url),
        (
            c.language.ui("packages.documentation"),
            &row.documentation_url,
        ),
    ] {
        if let Some(link) = url {
            let url = link.url.clone();
            links = links.child(
                line()
                    .id(name)
                    .control(name, c)
                    .role(gpui::Role::Link)
                    .cursor_pointer()
                    .gap(px(6.))
                    .hover(|d| d.underline())
                    .on_click(move |_, _, _| {
                        if let Err(err) = alcom_core::os::open_that(&url) {
                            log::error!("Could not open {url}: {err}");
                        }
                    })
                    .child(mark(Icon::ExternalLink, 15., c.sub))
                    .child(name),
            );
        }
    }
    let mut deps = div().flex_1().min_w_0();
    if let Some(pkg) = target {
        deps = deps
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c.text)
                    .child(c.language.message(
                        "packages.dependencies",
                        Values::new().var("name", to_version_string(&pkg.version)),
                    )),
            )
            .child(if pkg.vpm_dependencies.is_empty() {
                c.language.ui("packages.no_package_dependencies").to_owned()
            } else {
                pkg.vpm_dependencies.join(", ")
            });
    }
    if !required_by.is_empty() {
        deps = deps.child(c.language.message(
            "packages.required_by",
            Values::new().var("packages", required_by.join(", ")),
        ));
    }
    if row.installed.as_ref().is_some_and(|p| p.yanked) {
        deps = deps.child(
            div().text_color(c.warning).child(
                c.language
                    .ui("packages.the_installed_version_has_been_withdrawn"),
            ),
        );
    }
    if row.latest.has_unity_incompatible_latest() {
        deps = deps.child(
            div().text_color(c.warning).child(
                c.language
                    .ui("packages.newer_version_requires_different_unity_version"),
            ),
        );
    }
    let description = if row.description.is_empty() {
        installed
            .and_then(|p| p.description.clone())
            .unwrap_or_else(|| row.id.clone())
    } else {
        row.description.clone()
    };
    div()
        .ml(px(col.padding + col.gap + 16.))
        .mr(px(col.padding))
        .py(px(if s.compact { 10. } else { 15. }))
        .border_t_1()
        .border_color(c.tint)
        .flex()
        .flex_col()
        .gap(px(14.))
        .child(
            div()
                .flex()
                .gap(px(18.))
                .when(s.inner < 610., |d| d.flex_col())
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .text_color(c.text)
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(source(row, c.language)),
                        )
                        .child(description),
                )
                .child(deps),
        )
        .when(
            row.changelog_url.is_some() || row.documentation_url.is_some(),
            |d| d.child(links),
        )
}
