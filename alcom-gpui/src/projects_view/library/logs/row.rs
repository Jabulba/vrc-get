// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::logs::{message_first_line, message_is_long, timestamp};
use gpui::{HighlightStyle, StyledText};

#[derive(Clone, Copy)]
pub(super) struct Columns {
    time: f32,
    level: f32,
    source: f32,
    gap: f32,
}

pub(super) fn columns(s: Size, lang: Language, window: &Window) -> Columns {
    let [time, level, source, gap] = if s.inner <= 740. {
        [69., 68., 98., 8.]
    } else if s.inner <= 890. {
        [74., 74., 103., 10.]
    } else {
        [84., 86., 122., 12.]
    };
    let level = LEVELS
        .into_iter()
        .map(|l| style::label_width(window, crate::logs::localized_level(l, lang), 13.) + 23.)
        .fold(level, f32::max);
    Columns {
        time,
        level,
        source,
        gap,
    }
}

fn padded(d: Div, s: Size) -> Div {
    d.pl(px(edge(s)))
        .pr(px(edge(s) - 5.))
        .py(px(if s.compact { 5. } else { 10. }))
        .line_height(px(21.))
}

pub(super) fn header(c: Palette, s: Size, cols: Columns) -> Div {
    padded(line(), s)
        .gap(px(cols.gap))
        .flex_shrink_0()
        .rounded_t(px(11.))
        .bg(strip(c))
        .border_b_1()
        .border_color(c.border)
        .text_size(px(12.))
        .text_color(c.sub)
        .font_weight(FontWeight::SEMIBOLD)
        .child(div().w(px(cols.time)).child(c.language.ui("logs.time")))
        .child(div().w(px(cols.level)).child(c.language.ui("logs.level")))
        .child(
            div()
                .w(px(cols.source))
                .child(c.language.ui("common.source")),
        )
        .child(c.language.ui("logs.message"))
}

// Log targets are module paths. Keep the exact path in the tooltip and copy.
fn source(target: &str, lang: Language) -> &str {
    match target.rsplit("::").next().unwrap_or(target) {
        "unity_hub_update" | "unity_hub" => "Unity Hub",
        "projects" | "project" => lang.ui("common.projects"),
        "templates" => lang.ui("common.templates"),
        "repo_holder" | "repositories" => lang.ui("common.repositories"),
        "package_collection" | "packages" => lang.ui("common.packages"),
        "alcom" | "alcom_gpui" | "alcom_core" => "ALCOM",
        other => other,
    }
}

// GPUI highlight ranges are byte offsets into the original UTF-8 string.
// Unicode lowercasing can change byte lengths or produce multiple characters.
pub(super) fn matches(text: &str, query: &str) -> Vec<Range<usize>> {
    if query.is_empty() {
        return Vec::new();
    }
    let lower = text.to_lowercase();
    let ranges = lower.match_indices(query).map(|(i, m)| i..i + m.len());
    if text.is_ascii() {
        return ranges.collect();
    }
    let mut hits = ranges.peekable();
    let mut result = Vec::new();
    let mut folded = 0;
    let mut start = 0;
    for (i, ch) in text.char_indices() {
        let Some(hit) = hits.peek() else { break };
        let next = folded + ch.to_lowercase().map(char::len_utf8).sum::<usize>();
        if (folded..next).contains(&hit.start) {
            start = i;
        }
        if hit.end <= next {
            result.push(start..i + ch.len_utf8());
            hits.next();
        }
        folded = next;
    }
    result
}

fn highlighted(text: &str, query: &str, c: Palette) -> StyledText {
    let highlight = HighlightStyle {
        background_color: Some(rgb(if c.base.r < 0.5 { 0x654d1d } else { 0xffeda7 }).into()),
        color: Some(c.text.into()),
        ..Default::default()
    };
    StyledText::new(text.to_owned())
        .with_highlights(matches(text, query).into_iter().map(|r| (r, highlight)))
}

impl ProjectsView {
    pub(super) fn log_row(
        &self,
        row: usize,
        c: Palette,
        s: Size,
        cols: Columns,
        cx: &mut Context<Self>,
    ) -> Div {
        let logs = self.logs.as_ref().unwrap();
        let session = &logs.session;
        let i = session.rows[row];
        let entry = &logs.entries()[i];
        let message = entry.message();
        let long = message_is_long(message);
        let open = long && session.is_expanded(i, message);
        let level = entry.level();
        let (icon, ink) = level_style(c, level);
        let accent = open || level == LogLevel::Error;
        let stacked = s.inner <= 660.;
        let meta_size = if stacked { 12. } else { 13. };
        let time = entry.time();
        let stamp = timestamp(entry);
        let target = entry.target().to_string();
        let time = div()
            .id(("log-time", i))
            .flex_shrink_0()
            .when(!stacked, |d| d.w(px(cols.time)))
            .text_color(c.sub)
            .font_family(crate::i18n::RichStyle::default().mono_family)
            .text_size(px(if stacked { 12. } else { 12.5 }))
            .child(format!(
                "{:02}:{:02}:{:02}",
                time.hour(),
                time.minute(),
                time.second()
            ))
            .tooltip(move |_, cx| cx.new(|_| Hint(stamp.clone(), c)).into());
        let severity = line()
            .gap(px(7.))
            .flex_shrink_0()
            .when(!stacked, |d| d.w(px(cols.level)))
            .text_size(px(meta_size))
            .text_color(ink)
            .font_weight(FontWeight::SEMIBOLD)
            .child(mark(icon, 15., ink))
            .child(crate::logs::localized_level(level, c.language));
        let origin = div()
            .id(("log-source", i))
            .truncate()
            .min_w_0()
            .when(stacked, |d| d.flex_1())
            .when(!stacked, |d| d.w(px(cols.source)).flex_shrink_0())
            .text_color(c.sub)
            .text_size(px(meta_size))
            .child(source(&target, c.language).to_string())
            .tooltip(move |_, cx| cx.new(|_| Hint(target.clone(), c)).into());
        let copy = c
            .button(("copy-log", i), "", Some(Icon::Copy), Tone::Bare, 27.)
            .aria_label(c.language.ui("logs.copy_log_entry"))
            .aria_description(format!(
                "{} · {} · {message}",
                crate::logs::localized_level(level, c.language),
                entry.target()
            ))
            .debug_selector(move || format!("copy-log-{i}"))
            .my(px(-3.))
            .when(!open, |d| {
                d.opacity(0.).group_hover("log-row", |d| d.opacity(1.))
            })
            .tooltip(move |_, cx| {
                cx.new(|_| Hint(c.language.ui("logs.copy_entry").into(), c))
                    .into()
            })
            .on_click(cx.listener(move |v, _, _, cx| v.copy_logs(Some(i), cx)));
        let content = if long {
            self.log_details(i, open, c, s, cx)
        } else {
            column().child(highlighted(message, &session.query, c))
        };
        let body = if stacked {
            let meta = line()
                .gap(px(if s.inner <= 395. { 9. } else { 12. }))
                .child(time)
                .child(severity)
                .child(origin)
                .child(copy);
            column().gap(px(3.)).child(meta).child(content)
        } else {
            line()
                .items_start()
                .gap(px(cols.gap))
                .child(time)
                .child(severity)
                .child(origin)
                .child(content.flex_1())
                .child(copy)
        };
        padded(body, s)
            .relative()
            .group("log-row")
            .w_full()
            .text_size(px(if s.compact { 13. } else { 13.5 }))
            .when(row + 1 < session.rows.len(), |d| {
                d.border_b_1().border_color(c.border.opacity(0.78))
            })
            .when(!accent, |d| d.hover(move |d| d.bg(c.soft)))
            .when(accent, |d| {
                d.bg(c.card.blend(ink.opacity(0.06))).child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left_0()
                        .w(px(3.))
                        .bg(ink),
                )
            })
    }

    fn log_details(
        &self,
        i: usize,
        open: bool,
        c: Palette,
        s: Size,
        cx: &mut Context<Self>,
    ) -> Div {
        let logs = self.logs.as_ref().unwrap();
        let entry = &logs.entries()[i];
        let message = entry.message();
        let query = &logs.session.query;
        let (_, ink) = level_style(c, entry.level());
        let label = line()
            .id(("log-details", i))
            .control(c.language.ui("logs.log_details"), c)
            .aria_expanded(open)
            .debug_selector(move || format!("log-details-{i}"))
            .ml(px(-3.))
            .items_start()
            .gap(px(6.))
            .cursor_pointer()
            .font_weight(FontWeight::SEMIBOLD)
            .when(open, |d| d.text_color(ink))
            .hover(move |d| d.text_color(ink))
            .on_click(cx.listener(move |v, _, _, cx| {
                v.logs.as_mut().unwrap().toggle_details(i);
                cx.notify();
            }))
            .child(
                mark(
                    if open {
                        Icon::ChevronDown
                    } else {
                        Icon::ChevronRight
                    },
                    15.,
                    ink,
                )
                .mt(px(3.)),
            )
            .child(
                div()
                    .min_w_0()
                    .child(highlighted(message_first_line(message), query, c)),
            );
        let mut body = column();
        if open {
            body = body.child(label).child(
                div()
                    .mt(px(9.))
                    .mb(px(3.))
                    .py(px(11.))
                    .px(px(14.))
                    .rounded(px(7.))
                    .bg(c.base)
                    .border_1()
                    .border_color(c.border)
                    .text_color(c.sub)
                    .text_size(px(12.))
                    .line_height(px(21.))
                    .font_family(crate::i18n::RichStyle::default().mono_family)
                    .child(highlighted(message.split_once('\n').unwrap().1, query, c)),
            );
        } else {
            let more = div()
                .flex_shrink_0()
                .text_size(px(11.5))
                .text_color(c.sub)
                .font_weight(FontWeight::NORMAL)
                .child(
                    c.language
                        .quantity("logs.more_lines", message.matches('\n').count()),
                );
            body = body.child(if s.inner <= 740. {
                label
                    .flex_wrap()
                    .child(more.w_full().ml(px(21.)).line_height(px(12.)))
            } else {
                label.child(more.ml(px(2.)))
            });
        }
        body
    }
}
