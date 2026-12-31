// SPDX-License-Identifier: MPL-2.0

//! Native log viewer backed by LogScreen.
mod row;
#[cfg(test)]
pub(super) mod tests;

use super::*;
use crate::logs::{level_name, session::LEVELS};
use gpui::{Rgba, rgb};
use resources::{column, line, switch};
use style::{Hint, Tone, mark};

fn level_style(c: Palette, level: LogLevel) -> (Icon, Rgba) {
    let dark = c.base.r < 0.5;
    match level {
        LogLevel::Info => (Icon::Info, rgb(if dark { 0x8cbdff } else { 0x2865b9 })),
        LogLevel::Warn => (Icon::TriangleAlert, c.warning),
        LogLevel::Error => (Icon::CircleX, rgb(if dark { 0xff9090 } else { 0xb7253f })),
        LogLevel::Debug | LogLevel::Trace => {
            (Icon::Bug, rgb(if dark { 0xc5a6fc } else { 0x744ab7 }))
        }
    }
}

const PANEL_RADIUS: f32 = 12.;

fn edge(s: Size) -> f32 {
    if s.inner <= 395. {
        11.
    } else if s.inner <= 890. {
        14.
    } else if s.compact {
        13.
    } else {
        18.
    }
}

fn strip(c: Palette) -> Rgba {
    if c.base.r < 0.5 { c.field } else { c.soft }
}

impl ProjectsView {
    pub(in crate::projects_view) fn logs_body(
        &mut self,
        c: Palette,
        s: Size,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let logs = self.logs.as_mut().unwrap();
        if logs.listener.is_none() {
            let changed = logs.changed.clone();
            logs.listener = Some(cx.spawn(async move |view, cx| {
                loop {
                    changed.notified().await;
                    if view.update(cx, |_, cx| cx.notify()).is_err() {
                        break;
                    }
                }
            }));
        }
        logs.sync_session(s.compact);
        let search = logs
            .search_fh
            .get_or_insert_with(|| cx.focus_handle())
            .clone();
        let focus = logs
            .session
            .focus
            .get_or_insert_with(|| cx.focus_handle())
            .clone();
        let empty = logs.session.rows.is_empty();
        let list = logs.session.list.clone();
        let mut panel = column()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .rounded(px(PANEL_RADIUS))
            .bg(c.card)
            .border_1()
            .border_color(c.border);
        let columns = row::columns(s, c.language, window);
        if s.inner > 660. {
            panel = panel.child(row::header(c, s, columns));
        }
        if empty {
            panel = panel.child(self.empty_logs(c, s, cx));
        } else {
            let rows = gpui::list(
                list,
                cx.processor(move |v, index, _, cx| {
                    v.log_row(index, c, s, columns, cx).into_any_element()
                }),
            )
            .flex_1()
            .min_h_0()
            .w_full();
            panel = panel.child(
                column()
                    .id("session-logs")
                    .track_focus(&focus.clone().tab_stop(true))
                    .role(gpui::Role::List)
                    .aria_label(c.language.ui("logs.session_logs"))
                    .keyboard_outline(c.accent)
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .on_mouse_down(gpui::MouseButton::Left, move |_, window, cx| {
                        focus.focus(window, cx)
                    })
                    .on_key_down(cx.listener(Self::log_list_key))
                    .child(rows),
            );
        }
        if s.inner <= 660. && !empty {
            // With no header, even a partially scrolled row can touch the
            // corners. GPUI clips lists to a rectangle, so mask the outside
            // of the top arc, then restore the panel's one-pixel rim.
            panel = panel
                .relative()
                .child(
                    div()
                        .absolute()
                        .inset(px(-PANEL_RADIUS - 1.))
                        .rounded(px(PANEL_RADIUS * 2.))
                        .border(px(PANEL_RADIUS))
                        .border_color(c.base),
                )
                .child(
                    div()
                        .absolute()
                        .inset(px(-1.))
                        .rounded(px(PANEL_RADIUS))
                        .border_1()
                        .border_color(c.border),
                );
        }
        column()
            .flex_1()
            .min_h_0()
            .text_color(c.text)
            .child(self.logs_heading(c, s, empty, window, cx))
            .child(self.logs_toolbar(search, c, s, window, cx))
            .child(panel.child(self.logs_footer(c, s, cx)))
    }

    fn log_list_key(&mut self, event: &gpui::KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(logs) = self.logs.as_mut() else {
            return;
        };
        let list = &logs.session.list;
        let page = (list.viewport_bounds().size.height - px(21.)).max(px(1.));
        match event.keystroke.key.as_str() {
            "home" => list.scroll_to(gpui::ListOffset::default()),
            "end" => {
                if !logs.auto_scroll() {
                    logs.toggle_auto_scroll();
                }
            }
            "pageup" => list.scroll_by(-page),
            "pagedown" => list.scroll_by(page),
            "up" => list.scroll_by(px(-42.)),
            "down" => list.scroll_by(px(42.)),
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn copy_logs(&mut self, entry: Option<usize>, cx: &mut Context<Self>) {
        let Some(logs) = self.logs.as_ref() else {
            return;
        };
        // LogEntry's Display includes the precise time, original target and
        // entire message, including lines currently folded out of sight.
        let (text, status) = if let Some(i) = entry {
            (
                logs.entries()[i].to_string(),
                self.language.ui("logs.log_entry_copied"),
            )
        } else {
            let lines: Vec<_> = logs
                .session
                .rows
                .iter()
                .map(|&i| logs.entries()[i].to_string())
                .collect();
            (
                lines.join("\n"),
                self.language.ui("logs.visible_logs_copied"),
            )
        };
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
        self.push_toast(ToastKind::Success, status, cx);
    }

    fn logs_heading(
        &self,
        c: Palette,
        s: Size,
        empty: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let title_size = if s.pad <= 15. {
            25.
        } else if s.compact {
            26.
        } else {
            30.
        };
        let width = |key, size| style::label_width(window, c.language.ui(key), size);
        let actions_width = s.inner - width("common.logs", title_size) - 24.;
        let copy_width = width("logs.copy_visible", 13.5) + 28.;
        let with_labels = actions_width >= copy_width + width("logs.log_folder", 13.5) + 28.;
        let with_icons = actions_width >= copy_width + width("logs.log_folder", 13.5) + 76.;
        let action = |id: &'static str, label: &'static str, icon, tone| {
            let show_label =
                with_labels || id == "copy-logs" && actions_width >= copy_width + s.control;
            if show_label {
                c.button(id, label, with_icons.then_some(icon), tone, s.control)
            } else {
                c.button(id, "", Some(icon), tone, s.control)
                    .aria_label(label)
                    .tooltip(move |_, cx| cx.new(|_| Hint(label.into(), c)).into())
            }
        };
        line()
            .justify_between()
            .flex_shrink_0()
            .mb(px(if s.pad <= 15. {
                16.
            } else if s.compact {
                19.
            } else {
                24.
            }))
            .child(
                div()
                    .font_weight(FontWeight::BOLD)
                    .line_height(px(if s.compact || s.pad <= 15. { 31. } else { 36. }))
                    .text_size(px(title_size))
                    .child(c.language.ui("common.logs")),
            )
            .child(
                line()
                    .gap(px(10.))
                    .child(
                        action(
                            "log-folder",
                            c.language.ui("logs.log_folder"),
                            Icon::FolderOpen,
                            Tone::Solid,
                        )
                        .on_click(
                            cx.listener(|v, _, _, _| v.logs.as_mut().unwrap().open_logs_folder()),
                        ),
                    )
                    .child(
                        action(
                            "copy-logs",
                            c.language.ui("logs.copy_visible"),
                            Icon::Copy,
                            Tone::Primary,
                        )
                        .debug_selector(|| "copy-logs".into())
                        .when(empty, |b| b.opacity(0.5).unavailable(c.language))
                        .when(!empty, |b| {
                            b.on_click(cx.listener(|v, _, _, cx| v.copy_logs(None, cx)))
                        }),
                    ),
            )
    }

    fn logs_toolbar(
        &self,
        search: FocusHandle,
        c: Palette,
        s: Size,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let logs = self.logs.as_ref().unwrap();
        let small = s.inner <= 515.;
        let max_count = LEVELS
            .iter()
            .map(|&level| logs.session.count(level))
            .max()
            .unwrap_or_default();
        let gap = if s.inner <= 395. { 5. } else { 7. };
        let font_size = if small { 12.5 } else { 13. };
        let pad = if small {
            6.
        } else if s.inner <= 890. {
            9.
        } else {
            11.
        };
        let label_width = |level| {
            style::label_width(
                window,
                crate::logs::localized_level(level, c.language),
                font_size,
            )
        };
        let labels = LEVELS.map(label_width);
        let max_label = labels.into_iter().fold(0f32, f32::max);
        let count_width = max_count.to_string().len() as f32 * 8.;
        let chip = 2. * pad + count_width + 8.;
        let total = labels.iter().sum::<f32>() + LEVELS.len() as f32 * (chip + gap + 21.);
        // Leave room for the search field and display button. Long level
        // names can share two rows without covering the adjacent controls.
        let stacked = s.inner <= 660. || total + 220. > s.inner;
        let cell = (s.inner + gap) / LEVELS.len() as f32 - gap;
        let pairs = stacked && max_label + chip > cell;
        let width = if pairs { (s.inner - gap) / 2. } else { cell };
        let icons = !stacked || s.inner > 395. && max_label + chip + 21. <= width;
        let stacked_counts = stacked && max_label + chip > width;
        let levels = line()
            .gap(px(gap))
            .when(pairs, |d| d.flex_wrap())
            .when(!stacked, |d| d.ml_auto().flex_shrink_0())
            .children(LEVELS.into_iter().map(|level| {
                let (icon, color) = level_style(c, level);
                let enabled = logs.levels().contains(&level);
                let ink = if enabled { color } else { c.sub };
                let tint = |alpha| c.base.blend(color.opacity(alpha));
                let hover = if enabled { tint(0.17) } else { c.hover };
                let count = logs.session.count(level);
                line()
                    .id(("log-level", level as usize))
                    .control(
                        format!(
                            "{} ({count})",
                            crate::logs::localized_level(level, c.language)
                        ),
                        c,
                    )
                    .aria_toggled(enabled.into())
                    .debug_selector(move || format!("log-{}", level_name(level)))
                    .justify_center()
                    .h(px(s.control))
                    .rounded(px(9.))
                    .border_1()
                    .border_color(if enabled { tint(0.23) } else { c.border })
                    .bg(if enabled { tint(0.09) } else { c.field })
                    .text_color(ink)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(font_size))
                    .px(px(pad))
                    .gap(px(if small { 4. } else { 6. }))
                    .when(stacked, |d| d.w(px(width)).flex_shrink_0())
                    .cursor_pointer()
                    .hover(move |d| d.bg(hover))
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.logs.as_mut().unwrap().toggle_level(level);
                        cx.notify();
                    }))
                    .when(stacked_counts, |d| {
                        d.flex_col().gap_0().line_height(px(14.)).text_size(px(12.))
                    })
                    .when(icons, |d| d.child(mark(icon, 15., ink)))
                    .tooltip(move |_, cx| {
                        cx.new(|_| {
                            Hint(
                                c.language.message(
                                    if enabled { "logs.hide" } else { "logs.show" },
                                    Values::new().count(count as i64).var(
                                        "level",
                                        crate::logs::localized_level(level, c.language),
                                    ),
                                ),
                                c,
                            )
                        })
                        .into()
                    })
                    .child(crate::logs::localized_level(level, c.language))
                    .child(div().text_size(px(12.)).child(count.to_string()))
            }));
        let controls = line()
            .gap(px(12.))
            .child(self.workspace_search(search, c, s, window, cx));
        let display = self.display_trigger(c, s, window, cx);
        let toolbar = if stacked {
            column()
                .gap(px(8.))
                .child(controls.child(display))
                .child(levels)
        } else {
            controls.child(levels).child(display)
        };
        toolbar.flex_shrink_0().mb(px(if s.pad <= 15. {
            15.
        } else if s.compact || s.pad <= 22. {
            17.
        } else {
            21.
        }))
    }

    fn empty_logs(&self, c: Palette, s: Size, cx: &mut Context<Self>) -> Div {
        let logs = self.logs.as_ref().unwrap();
        let no_filter =
            logs.search().is_empty() && LEVELS.iter().all(|l| logs.levels().contains(l));
        column()
            .flex_1()
            .min_h_0()
            .items_center()
            .justify_center()
            .gap(px(9.))
            .px(px(15.))
            .text_center()
            .text_color(c.sub)
            .child(mark(Icon::FolderSearch, 32., c.sub))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c.text)
                    .text_size(px(17.))
                    .child(if no_filter {
                        c.language.ui("logs.no_log_entries_yet")
                    } else {
                        c.language.ui("logs.no_matching_entries")
                    }),
            )
            .child(if no_filter {
                c.language.ui("logs.new_entries_will_appear_here")
            } else if logs.levels().is_empty() {
                c.language.ui("logs.choose_at_least_one_log_level")
            } else {
                c.language.ui("logs.try_another_search_enable_more_levels")
            })
            .when(!no_filter, |d| {
                d.child(
                    c.button(
                        "reset-logs",
                        c.language.ui("logs.reset_filters"),
                        Some(Icon::RotateCcw),
                        Tone::Solid,
                        s.control,
                    )
                    .debug_selector(|| "reset-logs".into())
                    .mt(px(6.))
                    .on_click(cx.listener(|v, _, window, cx| {
                        let logs = v.logs.as_mut().unwrap();
                        if !LEVELS.iter().all(|l| logs.levels().contains(l)) {
                            logs.set_levels(LEVELS.to_vec());
                        }
                        v.set_log_search("", cx);
                        v.focus_search(window, cx);
                    })),
                )
            })
    }

    fn logs_footer(&self, c: Palette, s: Size, cx: &mut Context<Self>) -> Div {
        let logs = self.logs.as_ref().unwrap();
        let visible = logs.session.rows.len();
        let total = logs.entries().len();
        let pending = logs.session.pending();
        let jump = !logs.auto_scroll() && visible != 0;
        let count = if visible == total {
            c.language.quantity("logs.entries", total)
        } else {
            c.language.message(
                "logs.filtered",
                Values::new()
                    .count(total as i64)
                    .var("visible", visible.to_string()),
            )
        };
        let tiny = s.inner <= 355.;
        let status = line()
            .gap(px(9.))
            .when(s.inner > 740. || (tiny && !jump), |d| {
                d.child(div().size(px(7.)).rounded_full().bg(c.accent))
                    .child(c.language.ui("logs.current_session"))
                    .child("·")
            })
            .child(div().truncate().child(count));
        let progress = line()
            .when(tiny, |d| d.w_full())
            .gap(px(if s.inner <= 740. { 7. } else { 14. }))
            .when(!jump || s.inner > 515. || tiny, |d| d.child(status))
            .when(jump, |d| {
                d.child(
                    c.button(
                        "jump-to-latest",
                        if pending == 0 {
                            c.language.ui("logs.jump_to_latest").to_string()
                        } else {
                            c.language.message(
                                "logs.new_entries",
                                Values::new().var("pending", pending.to_string()),
                            )
                        },
                        Some(Icon::ArrowDownToLine),
                        Tone::Active,
                        30.,
                    )
                    .debug_selector(|| "jump-to-latest".into())
                    .when(tiny, |d| d.ml_auto())
                    .px(px(if s.inner <= 660. { 6. } else { 9. }))
                    .text_size(px(12.5))
                    .on_click(cx.listener(|v, _, _, cx| {
                        let logs = v.logs.as_mut().unwrap();
                        if !logs.auto_scroll() {
                            logs.toggle_auto_scroll();
                        }
                        cx.notify();
                    })),
                )
            });
        line()
            .flex_shrink_0()
            .gap(px(if s.inner <= 740. { 7. } else { 14. }))
            .when(tiny, |d| {
                d.flex_col().justify_between().gap(px(3.)).py(px(6.))
            })
            .px(px(edge(s)))
            .h(px(if tiny {
                if jump { 67. } else { 60. }
            } else if s.inner <= 395. {
                45.
            } else if s.compact {
                43.
            } else {
                51.
            }))
            .bg(strip(c))
            .rounded_b(px(11.))
            .border_t_1()
            .border_color(c.border)
            .text_color(c.sub)
            .text_size(px(if s.inner <= 660. { 12. } else { 13. }))
            .font_weight(FontWeight::MEDIUM)
            .child(progress)
            .child(
                line()
                    .id("log-auto-scroll")
                    .control(c.language.ui("logs.auto_scroll"), c)
                    .role(gpui::Role::Switch)
                    .aria_toggled(logs.auto_scroll().into())
                    .debug_selector(|| "log-auto-scroll".into())
                    .ml_auto()
                    .flex_shrink_0()
                    .gap(px(if s.inner <= 660. { 6. } else { 10. }))
                    .text_color(c.text)
                    .cursor_pointer()
                    .on_click(cx.listener(|v, _, _, cx| {
                        v.logs.as_mut().unwrap().toggle_auto_scroll();
                        cx.notify();
                    }))
                    .child(c.language.ui("logs.auto_scroll"))
                    .child(switch(c, logs.auto_scroll())),
            )
    }
}
