/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! Renders parsed locale strings ([`RichText`]) as gpui [`StyledText`].
//!
//! The visual vocabulary mirrors the old UI's CSS for the `<Trans>`
//! components (verified against `vrc-get-gui`'s `index.css`):
//! - `<b>` / `<strong>` — bold;
//! - `<i>` — italic;
//! - `<code>` — monospace family, no background chip;
//! - `<path>` — monospace-free chip: light background + foreground tint
//!   (the old UI's `path` class, `--bg-color`-ish chip on the dark theme);
//! - `<l>` — underlined (link color inherited);
//! - `<ExternalLink href>` — underlined only when `href` is non-empty;
//! - `<br>` — a forced line break (`\n`);
//! - unknown tags — children as plain text, never markup.
//!
//! Font size is inherited from the window's text style; runs only carry
//! family/weight/style/color/background/underline, like every other gpui
//! element in this crate.

use gpui::{
    Font, FontStyle, FontWeight, Hsla, SharedString, StyledText, TextRun, UnderlineStyle, px, rgb,
};

use crate::i18n::{InlineTag, RichNode, RichText};

/// The visual style a [`RichText`] is rendered with.
///
/// Defaults mirror the old UI's dark theme (see module docs). The scaffold
/// does not yet expose a theme system (ticket #010 owns widgets/themeing), so
/// these are constants for now; callers may override any field.
#[derive(Debug, Clone, PartialEq)]
pub struct RichStyle {
    /// Foreground color of normal text.
    pub base_color: Hsla,
    /// Font family of normal text.
    pub base_family: SharedString,
    /// Font family of `<code>` runs (the old UI's `--font-mono`).
    pub mono_family: SharedString,
    /// Chip background of `<path>` runs.
    pub chip_background: Hsla,
    /// Chip foreground of `<path>` runs.
    pub chip_foreground: Hsla,
}

impl Default for RichStyle {
    fn default() -> Self {
        Self {
            base_color: Hsla::from(rgb(0xfafafa)),
            base_family: gpui::font(".SystemUIFont").family,
            mono_family: SharedString::from(default_mono_family()),
            chip_background: Hsla::from(rgb(0x2f2f32)),
            chip_foreground: Hsla::from(rgb(0xfafafa)),
        }
    }
}

/// The old UI resolves `--font-mono: consolas, monospace` through the browser;
/// here the first platform-appropriate family wins, with `.SystemUIFont` as
/// the generic fallback (which ends in the system's monospace font).
fn default_mono_family() -> &'static str {
    if cfg!(target_os = "macos") {
        "Menlo"
    } else if cfg!(target_os = "windows") {
        "Consolas"
    } else if cfg!(target_os = "linux") {
        "Noto Sans Mono"
    } else {
        ".SystemUIFont"
    }
}

/// The resolved per-run style during flattening.
#[derive(Debug, Clone, PartialEq)]
struct SegStyle {
    family: SharedString,
    weight: FontWeight,
    italic: bool,
    color: Hsla,
    background: Option<Hsla>,
    underline: bool,
}

impl RichStyle {
    /// Builds the [`StyledText`] for a parsed translation. Adjacent runs with
    /// identical style are merged, so the run count stays small.
    pub fn styled_text(&self, rich: &RichText) -> StyledText {
        let (text, runs) = self.styled_parts(rich);
        StyledText::new(text).with_runs(runs)
    }

    /// [`RichStyle::styled_text`]'s raw parts: the plain text and its
    /// covering runs. A host that stores a title across frames (the toast
    /// widget) rebuilds the element from these.
    pub fn styled_parts(&self, rich: &RichText) -> (String, Vec<TextRun>) {
        let base = SegStyle {
            family: self.base_family.clone(),
            weight: FontWeight::NORMAL,
            italic: false,
            color: self.base_color,
            background: None,
            underline: false,
        };
        let mut segs: Vec<(SegStyle, String)> = Vec::new();
        flatten(self, &base, rich.nodes(), &mut segs);

        let mut text = String::new();
        let mut runs = Vec::with_capacity(segs.len());
        for (seg, chunk) in segs {
            text.push_str(&chunk);
            runs.push(TextRun {
                len: chunk.len(),
                font: Font {
                    family: seg.family,
                    weight: seg.weight,
                    style: if seg.italic {
                        FontStyle::Italic
                    } else {
                        FontStyle::Normal
                    },
                    ..Default::default()
                },
                color: seg.color,
                background_color: seg.background,
                underline: seg.underline.then(|| UnderlineStyle {
                    thickness: px(1.0),
                    // None inherits the run color, like the old UI's links.
                    color: None,
                    wavy: false,
                }),
                strikethrough: None,
            });
        }
        debug_assert_eq!(
            runs.iter().map(|run| run.len).sum::<usize>(),
            text.len(),
            "text run lengths must cover the whole string"
        );
        (text, runs)
    }
}

/// Walks the tree, emitting style-resolved text chunks (merging neighbours).
fn flatten(
    style: &RichStyle,
    base: &SegStyle,
    nodes: &[RichNode],
    out: &mut Vec<(SegStyle, String)>,
) {
    for node in nodes {
        match node {
            RichNode::Text(text) => push_seg(out, base.clone(), text.clone()),
            RichNode::Element { tag, children } => match tag {
                InlineTag::Break => push_seg(out, base.clone(), "\n".to_string()),
                InlineTag::Bold | InlineTag::Strong => {
                    let mut seg = base.clone();
                    seg.weight = FontWeight::BOLD;
                    flatten(style, &seg, children, out);
                }
                InlineTag::Italic => {
                    let mut seg = base.clone();
                    seg.italic = true;
                    flatten(style, &seg, children, out);
                }
                InlineTag::Code => {
                    let mut seg = base.clone();
                    seg.family = style.mono_family.clone();
                    flatten(style, &seg, children, out);
                }
                InlineTag::Path => {
                    let mut seg = base.clone();
                    seg.background = Some(style.chip_background);
                    seg.color = style.chip_foreground;
                    flatten(style, &seg, children, out);
                }
                InlineTag::InternalLink => {
                    let mut seg = base.clone();
                    seg.underline = true;
                    flatten(style, &seg, children, out);
                }
                InlineTag::ExternalLink { href } => {
                    if !href.is_empty() {
                        let mut seg = base.clone();
                        seg.underline = true;
                        flatten(style, &seg, children, out);
                    } else {
                        // The old UI renders a no-href link as plain text.
                        flatten(style, base, children, out);
                    }
                }
                InlineTag::Unknown(_) => flatten(style, base, children, out),
            },
        }
    }
}

fn push_seg(out: &mut Vec<(SegStyle, String)>, seg: SegStyle, chunk: String) {
    if chunk.is_empty() {
        return;
    }
    if out.last().is_some_and(|(last, _)| *last == seg) {
        out.last_mut()
            .expect("checked just above")
            .1
            .push_str(&chunk);
    } else {
        out.push((seg, chunk));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flatten_merges_adjacent_equal_segments() {
        // "ab" + "cd" in the same style must collapse into one segment.
        let rich = RichText::new(vec![
            RichNode::Text("ab".into()),
            RichNode::Text("cd".into()),
        ]);
        let style = RichStyle::default();
        let base = SegStyle {
            family: style.base_family.clone(),
            weight: FontWeight::NORMAL,
            italic: false,
            color: style.base_color,
            background: None,
            underline: false,
        };
        let mut segs = Vec::new();
        flatten(&style, &base, rich.nodes(), &mut segs);
        assert_eq!(segs.len(), 1);
        assert_eq!(segs[0].1, "abcd");
    }

    #[test]
    fn flatten_resolves_each_tag() {
        let style = RichStyle::default();
        let base = SegStyle {
            family: style.base_family.clone(),
            weight: FontWeight::NORMAL,
            italic: false,
            color: style.base_color,
            background: None,
            underline: false,
        };
        let rich = RichText::new(vec![
            RichNode::Element {
                tag: InlineTag::Bold,
                children: vec![RichNode::Text("b".into())],
            },
            RichNode::Element {
                tag: InlineTag::Italic,
                children: vec![RichNode::Text("i".into())],
            },
            RichNode::Element {
                tag: InlineTag::Code,
                children: vec![RichNode::Text("c".into())],
            },
            RichNode::Element {
                tag: InlineTag::Path,
                children: vec![RichNode::Text("/p".into())],
            },
            RichNode::Element {
                tag: InlineTag::InternalLink,
                children: vec![RichNode::Text("l".into())],
            },
            RichNode::Element {
                tag: InlineTag::ExternalLink {
                    href: "https://x/".into(),
                },
                children: vec![RichNode::Text("e".into())],
            },
            RichNode::Element {
                tag: InlineTag::ExternalLink {
                    href: String::new(),
                },
                children: vec![RichNode::Text("n".into())],
            },
            RichNode::Element {
                tag: InlineTag::Unknown("foo".into()),
                children: vec![RichNode::Text("u".into())],
            },
        ]);
        let mut segs = Vec::new();
        flatten(&style, &base, rich.nodes(), &mut segs);
        let texts: Vec<&str> = segs.iter().map(|(_, t)| t.as_str()).collect();
        // Adjacent equal-style segments merge (see
        // `flatten_merges_adjacent_equal_segments`): "l" (internal link) and
        // "e" (external link) share the underline style → "le"; "n"
        // (external link without href — the old UI renders it plain) and "u"
        // (unknown tag) share the base style → "nu". The merges themselves
        // prove the styles matched.
        assert_eq!(texts, ["b", "i", "c", "/p", "le", "nu"]);
        let (bold, _): (&SegStyle, &String) = (&segs[0].0, &segs[0].1);
        assert_eq!(bold.weight, FontWeight::BOLD);
        assert!(segs[1].0.italic);
        assert_eq!(segs[2].0.family.as_ref(), style.mono_family.as_ref());
        assert_eq!(segs[3].0.background, Some(style.chip_background));
        // "le": both link forms are underlined.
        assert!(segs[4].0.underline);
        // "nu": a href-less external link and an unknown tag are plain.
        assert!(!segs[5].0.underline);
        assert_eq!(segs[5].0, base);
    }

    fn base(style: &RichStyle) -> SegStyle {
        SegStyle {
            family: style.base_family.clone(),
            weight: FontWeight::NORMAL,
            italic: false,
            color: style.base_color,
            background: None,
            underline: false,
        }
    }

    #[test]
    fn break_becomes_a_forced_line_break_segment() {
        let style = RichStyle::default();
        let rich = crate::i18n::rich_text::parse("a<br/>b");
        let mut segs = Vec::new();
        flatten(&style, &base(&style), rich.nodes(), &mut segs);
        let texts: Vec<&str> = segs.iter().map(|(_, t)| t.as_str()).collect();
        // All three share the base style, so merging collapses them into
        // one segment; the `<br/>` shows up as the forced `\n` in the text.
        assert_eq!(texts, ["a\nb"]);
    }

    #[test]
    fn styled_text_builds_covering_runs() {
        // `with_runs` panics unless the run lengths exactly cover the text,
        // and `styled_text` debug-asserts the same invariant. This mix
        // exercises merging (two adjacent `<b>` runs), breaks, and a raw
        // `\n`; reaching the end proves construction never violates it.
        // StyledText's fields are private, so content is asserted at the
        // flatten level instead.
        let style = RichStyle::default();
        let rich = crate::i18n::rich_text::parse(
            "plain <b>bold</b><b>more</b> <code>code</code><path>/a/b</path>\nsecond <br>third",
        );
        drop(style.styled_text(&rich));
    }

    #[test]
    fn empty_rich_text_yields_no_segments() {
        let style = RichStyle::default();
        let mut segs = Vec::new();
        flatten(&style, &base(&style), &[], &mut segs);
        assert!(segs.is_empty());
        drop(style.styled_text(&RichText::new(Vec::new())));
    }
}
