/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! The inline tag vocabulary of ALCOM locale strings, parsed into a tree.
//!
//! Mirrors the old UI's react-i18next `<Trans>` pipeline (verified against
//! react-i18next 17 + html-parse-stringify): the translated string is parsed
//! for the tags the UI knows, and everything else degrades instead of failing.
//!
//! The parser here is deliberately **lenient** — it runs on strings that may
//! contain interpolated runtime values (project paths, Unity versions), which
//! the key-completeness gate cannot inspect. Lenient means:
//! - a `<` not followed by a letter or `/` is literal text; a lone `>` is text;
//! - a closing tag that does not match the innermost open tag is literal text;
//! - an unterminated open tag (no `>`) is literal text;
//! - unclosed elements are auto-closed at end of input;
//! - attribute values other than `href` are ignored.
//!
//! Divergence from the old UI, by design (ticket #011): tags outside the
//! vocabulary render their children as plain text here. The shipping UI is
//! worse for `path`, `l`, and `strong` — locale strings carry them, but the
//! old UI's i18n config registers no component for them and shows their raw
//! markup (a pre-existing quirk); the new UI maps each to a styled span.
//! Locale strings never reach the screen as raw markup.

use std::borrow::Cow;

use crate::i18n::Values;

/// One inline tag of the locale-string vocabulary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InlineTag {
    /// `<br>` / `<br/>` — a forced line break.
    Break,
    /// `<b>` — bold.
    Bold,
    /// `<i>` — italic.
    Italic,
    /// `<code>` — monospace.
    Code,
    /// `<path>` — a filesystem path chip.
    Path,
    /// `<l>` — an internal (in-app) link.
    InternalLink,
    /// `<ExternalLink href="...">` — an external link. An empty `href`
    /// renders like the old UI's no-href case: plain text, no underline.
    ExternalLink { href: String },
    /// `<strong>` — not in the old UI's keep-list or `VGTrans` components
    /// (the shipping UI shows the raw markup); the new UI maps it to bold.
    Strong,
    /// A tag outside the vocabulary. Only reachable through interpolated
    /// runtime values (the gate rejects these in locale files); children
    /// render as plain text, never as markup.
    Unknown(String),
}

impl InlineTag {
    /// The tag name as it appears in locale strings, for close-tag matching.
    fn source_name(&self) -> &str {
        match self {
            InlineTag::Break => "br",
            InlineTag::Bold => "b",
            InlineTag::Italic => "i",
            InlineTag::Code => "code",
            InlineTag::Path => "path",
            InlineTag::InternalLink => "l",
            InlineTag::ExternalLink { .. } => "ExternalLink",
            InlineTag::Strong => "strong",
            InlineTag::Unknown(name) => name,
        }
    }
}

/// A node of the parsed translation tree.
#[derive(Debug, Clone, PartialEq)]
pub enum RichNode {
    Text(String),
    Element {
        tag: InlineTag,
        children: Vec<RichNode>,
    },
}

/// The tree the old UI's `<Trans>` would have rendered; the i18n module's
/// [`RichStyle`](crate::i18n::RichStyle) turns it into a `gpui::StyledText`.
#[derive(Debug, Clone, PartialEq)]
pub struct RichText {
    nodes: Vec<RichNode>,
}

impl RichText {
    pub(crate) fn new(nodes: Vec<RichNode>) -> Self {
        Self { nodes }
    }

    pub fn nodes(&self) -> &[RichNode] {
        &self.nodes
    }

    /// All text content concatenated; `<br>` becomes `\n`, tags disappear.
    /// Used by tests and as the safe fallback display of a rich string.
    pub fn to_plain_text(&self) -> String {
        let mut out = String::new();
        write_plain_text(&self.nodes, &mut out);
        out
    }

    /// The `<Trans>` second interpolation pass: every text node is
    /// interpolated again after parsing (values cannot create tags, but they
    /// can fill placeholders that survived the first pass).
    pub(crate) fn interpolate_text_nodes(self, values: &Values) -> Self {
        fn walk(nodes: Vec<RichNode>, values: &Values) -> Vec<RichNode> {
            nodes
                .into_iter()
                .map(|node| match node {
                    RichNode::Text(text) => match crate::i18n::interpolate(&text, values) {
                        Cow::Borrowed(_) => RichNode::Text(text),
                        Cow::Owned(owned) => RichNode::Text(owned),
                    },
                    RichNode::Element { tag, children } => RichNode::Element {
                        tag,
                        children: walk(children, values),
                    },
                })
                .collect()
        }
        RichText {
            nodes: walk(self.nodes, values),
        }
    }
}

fn write_plain_text(nodes: &[RichNode], out: &mut String) {
    for node in nodes {
        match node {
            RichNode::Text(text) => out.push_str(text),
            RichNode::Element { tag, children } => match tag {
                InlineTag::Break => out.push('\n'),
                _ => write_plain_text(children, out),
            },
        }
    }
}

/// Parses one (already first-pass interpolated) locale string leniently.
/// See the module docs for the degradation rules.
pub fn parse(raw: &str) -> RichText {
    let chars: Vec<char> = raw.chars().collect();
    let mut root: Vec<RichNode> = Vec::new();
    // Innermost open element: (tag, children so far).
    let mut stack: Vec<(InlineTag, Vec<RichNode>)> = Vec::new();
    let mut text = String::new();
    let mut pos = 0;

    macro_rules! push_node {
        ($node:expr) => {
            match stack.last_mut() {
                Some((_, children)) => children.push($node),
                None => root.push($node),
            }
        };
    }
    macro_rules! flush_text {
        () => {
            if !text.is_empty() {
                push_node!(RichNode::Text(std::mem::take(&mut text)));
            }
        };
    }

    while pos < chars.len() {
        if chars[pos] != '<' {
            text.push(chars[pos]);
            pos += 1;
            continue;
        }
        let next = chars.get(pos + 1).copied();
        match next {
            Some('/') => {
                // A closing tag attempt: `</name ... >`.
                if !chars.get(pos + 2).is_some_and(|c| c.is_ascii_alphabetic()) {
                    text.push('<');
                    pos += 1;
                    continue;
                }
                let mut i = pos + 2;
                let name_start = i;
                while i < chars.len() && chars[i].is_ascii_alphanumeric() {
                    i += 1;
                }
                let name: String = chars[name_start..i].iter().collect();
                let mut end = i;
                while end < chars.len() && chars[end].is_whitespace() {
                    end += 1;
                }
                let well_formed = end < chars.len() && chars[end] == '>';
                let matches_top = well_formed
                    && stack
                        .last()
                        .is_some_and(|(tag, _)| tag.source_name() == name);
                if matches_top {
                    flush_text!();
                    let (tag, children) = stack.pop().expect("checked above");
                    push_node!(RichNode::Element { tag, children });
                    pos = end + 1;
                } else {
                    // Not the innermost open tag (or malformed): literal text.
                    let literal_end = if well_formed { end + 1 } else { chars.len() };
                    text.extend(chars[pos..literal_end].iter());
                    pos = literal_end;
                }
            }
            Some(c) if c.is_ascii_alphabetic() => {
                // An opening tag attempt: `<name attrs>` or `<name attrs/>`.
                let mut i = pos + 1;
                let name_start = i;
                while i < chars.len() && chars[i].is_ascii_alphanumeric() {
                    i += 1;
                }
                let name: String = chars[name_start..i].iter().collect();

                // Find the tag's `>` outside of quoted attribute values.
                let mut j = i;
                let mut quote: Option<char> = None;
                let mut close: Option<usize> = None;
                while j < chars.len() {
                    let c = chars[j];
                    match quote {
                        Some(q) => {
                            if c == q {
                                quote = None;
                            }
                        }
                        None => {
                            if c == '\'' || c == '"' {
                                quote = Some(c);
                            } else if c == '>' {
                                close = Some(j);
                                break;
                            }
                        }
                    }
                    j += 1;
                }
                let Some(close) = close else {
                    // Unterminated tag: literal text, nothing is lost.
                    text.extend(chars[pos..].iter());
                    break;
                };
                let self_closing = close > 0 && chars[close - 1] == '/';
                let content_end = if self_closing { close - 1 } else { close };
                let href = extract_href(&chars[name_start + name.len()..content_end]);

                flush_text!();
                if name == "br" {
                    // Void: a break node, never stacked.
                    push_node!(RichNode::Element {
                        tag: InlineTag::Break,
                        children: Vec::new(),
                    });
                } else if self_closing {
                    // `<b/>` & co: an empty element (the gate rejects these in
                    // locale files; runtime values may still contain them).
                    push_node!(RichNode::Element {
                        tag: mapped_tag(&name, href),
                        children: Vec::new(),
                    });
                } else {
                    stack.push((mapped_tag(&name, href), Vec::new()));
                }
                pos = close + 1;
            }
            _ => {
                // `<` followed by anything else (space, digit, EOF, `/`
                // without a letter): literal text.
                text.push('<');
                pos += 1;
            }
        }
    }

    // End of input: flush and auto-close whatever is still open.
    flush_text!();
    while let Some((tag, children)) = stack.pop() {
        push_node!(RichNode::Element { tag, children });
    }

    RichText::new(root)
}

fn mapped_tag(name: &str, href: Option<String>) -> InlineTag {
    match name {
        "b" => InlineTag::Bold,
        "i" => InlineTag::Italic,
        "code" => InlineTag::Code,
        "path" => InlineTag::Path,
        "l" => InlineTag::InternalLink,
        "strong" => InlineTag::Strong,
        "ExternalLink" => InlineTag::ExternalLink {
            href: href.unwrap_or_default(),
        },
        other => InlineTag::Unknown(other.to_string()),
    }
}

/// Extracts the `href` attribute value (single- or double-quoted) from an
/// attribute region. Lenient: anything malformed yields `None`.
fn extract_href(attrs: &[char]) -> Option<String> {
    let mut i = 0;
    while i < attrs.len() {
        // Find a standalone `href`: the preceding character must not glue
        // it to a longer attribute name (`myhref=` is not `href=`).
        if attrs[i] != 'h' {
            i += 1;
            continue;
        }
        if i > 0
            && (attrs[i - 1].is_ascii_alphanumeric() || attrs[i - 1] == '-' || attrs[i - 1] == '_')
        {
            i += 1;
            continue;
        }
        if attrs[i..attrs.len().min(i + 4)] != ['h', 'r', 'e', 'f'][..] {
            i += 1;
            continue;
        }
        let after_name = i + 4;
        // `href` must stand alone: not glued to a longer attribute name.
        if after_name < attrs.len()
            && (attrs[after_name].is_ascii_alphanumeric()
                || attrs[after_name] == '-'
                || attrs[after_name] == '_')
        {
            i = after_name;
            continue;
        }
        let mut j = after_name;
        while j < attrs.len() && attrs[j].is_whitespace() {
            j += 1;
        }
        if j >= attrs.len() || attrs[j] != '=' {
            i = after_name;
            continue;
        }
        j += 1;
        while j < attrs.len() && attrs[j].is_whitespace() {
            j += 1;
        }
        if j >= attrs.len() || (attrs[j] != '\'' && attrs[j] != '"') {
            return None;
        }
        let quote = attrs[j];
        j += 1;
        let start = j;
        while j < attrs.len() && attrs[j] != quote {
            j += 1;
        }
        if j >= attrs.len() {
            // Unterminated quoted value.
            return None;
        }
        return Some(attrs[start..j].iter().collect());
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn element(tag: InlineTag, children: Vec<RichNode>) -> RichNode {
        RichNode::Element { tag, children }
    }

    fn text(s: &str) -> RichNode {
        RichNode::Text(s.to_string())
    }

    #[test]
    fn empty_input_is_empty() {
        assert_eq!(parse("").nodes(), &[]);
        assert_eq!(parse("").to_plain_text(), "");
    }

    #[test]
    fn parses_the_full_tag_vocabulary() {
        let rich = parse(
            "<b>bold</b><i>italic</i><code>code</code><path>/a/b</path><l>here</l><strong>strong</strong>",
        );
        assert_eq!(
            rich.nodes(),
            &[
                element(InlineTag::Bold, vec![text("bold")]),
                element(InlineTag::Italic, vec![text("italic")]),
                element(InlineTag::Code, vec![text("code")]),
                element(InlineTag::Path, vec![text("/a/b")]),
                element(InlineTag::InternalLink, vec![text("here")]),
                element(InlineTag::Strong, vec![text("strong")]),
            ]
        );
    }

    #[test]
    fn external_link_parses_quoted_href() {
        let single = parse(
            "<ExternalLink href='https://vpm-catalog.vercel.app/'>VPM Catalog</ExternalLink>",
        );
        assert_eq!(
            single.nodes(),
            &[element(
                InlineTag::ExternalLink {
                    href: "https://vpm-catalog.vercel.app/".into(),
                },
                vec![text("VPM Catalog")]
            )]
        );
        let double = parse(r#"<ExternalLink href="https://x/">y</ExternalLink>"#);
        assert_eq!(
            double.nodes(),
            &[element(
                InlineTag::ExternalLink {
                    href: "https://x/".into(),
                },
                vec![text("y")]
            )]
        );
    }

    #[test]
    fn external_link_without_href_is_plain() {
        let rich = parse("<ExternalLink>text</ExternalLink>");
        assert_eq!(
            rich.nodes(),
            &[element(
                InlineTag::ExternalLink {
                    href: String::new()
                },
                vec![text("text")]
            )]
        );
    }

    #[test]
    fn line_breaks_are_void_and_never_stacked() {
        let rich = parse("a<br/>b<br>c");
        assert_eq!(
            rich.nodes(),
            &[
                text("a"),
                element(InlineTag::Break, vec![]),
                text("b"),
                element(InlineTag::Break, vec![]),
                text("c"),
            ]
        );
        assert_eq!(rich.to_plain_text(), "a\nb\nc");
    }

    #[test]
    fn nesting_composes() {
        let rich = parse("<b><code>x</code></b>");
        assert_eq!(
            rich.nodes(),
            &[element(
                InlineTag::Bold,
                vec![element(InlineTag::Code, vec![text("x")])]
            )]
        );
    }

    #[test]
    fn text_around_tags_is_preserved() {
        let rich = parse("The new project will be at <path>{{path}}</path>.");
        assert_eq!(
            rich.nodes(),
            &[
                text("The new project will be at "),
                element(InlineTag::Path, vec![text("{{path}}")]),
                text("."),
            ]
        );
    }

    #[test]
    fn unclosed_elements_auto_close_at_eof() {
        let rich = parse("<b>bold <code>code");
        assert_eq!(
            rich.nodes(),
            &[element(
                InlineTag::Bold,
                vec![text("bold "), element(InlineTag::Code, vec![text("code")])]
            )]
        );
    }

    #[test]
    fn stray_and_mismatched_closers_are_literal_text() {
        // No open element at all.
        assert_eq!(parse("a</b>b").nodes(), &[text("a</b>b")]);
        // Closer does not match the innermost open tag: literal text,
        // merged into the surrounding text like the stray case above.
        assert_eq!(
            parse("<b><i>x</b>y</i>").nodes(),
            &[element(
                InlineTag::Bold,
                vec![element(InlineTag::Italic, vec![text("x</b>y")])]
            )]
        );
    }

    #[test]
    fn lone_angle_brackets_are_text() {
        assert_eq!(parse("a < b").nodes(), &[text("a < b")]);
        assert_eq!(parse("1<2").nodes(), &[text("1<2")]);
        assert_eq!(parse("trailing <").nodes(), &[text("trailing <")]);
        assert_eq!(parse("a > b").nodes(), &[text("a > b")]);
        assert_eq!(parse("</ not a tag").nodes(), &[text("</ not a tag")]);
    }

    #[test]
    fn unterminated_tag_is_literal_text() {
        assert_eq!(parse("a<b").nodes(), &[text("a<b")]);
        assert_eq!(
            parse("<b attr='unterminated").nodes(),
            &[text("<b attr='unterminated")]
        );
    }

    #[test]
    fn self_closing_non_void_is_an_empty_element() {
        let rich = parse("<b/>x");
        assert_eq!(rich.nodes(), &[element(InlineTag::Bold, vec![]), text("x")]);
    }

    #[test]
    fn unknown_tags_render_children_as_plain_text() {
        let rich = parse("<foo>bar</foo>");
        assert_eq!(
            rich.nodes(),
            &[element(InlineTag::Unknown("foo".into()), vec![text("bar")])]
        );
        assert_eq!(rich.to_plain_text(), "bar");
    }

    #[test]
    fn attributes_other_than_href_are_ignored() {
        let rich = parse(r#"<b class="x" id=y>z</b>"#);
        assert_eq!(rich.nodes(), &[element(InlineTag::Bold, vec![text("z")])]);
    }

    #[test]
    fn href_must_stand_alone() {
        // `myhref=` is not `href=`.
        let rich = parse("<ExternalLink myhref='x'>y</ExternalLink>");
        assert_eq!(
            rich.nodes(),
            &[element(
                InlineTag::ExternalLink {
                    href: String::new()
                },
                vec![text("y")]
            )]
        );
    }

    #[test]
    fn plain_text_drops_all_markup() {
        let rich = parse("a<b>bold</b><br/>c<code>d</code>");
        // Tags drop, `<br/>` becomes `\n`, and the text simply concatenates.
        assert_eq!(rich.to_plain_text(), "abold\ncd");
        // The ticket's invariant: no tag markup survives into plain text.
        let plain = rich.to_plain_text();
        for fragment in ["<b>", "</b>", "<br", "<code>", "</code>"] {
            assert!(!plain.contains(fragment), "{plain:?} contains {fragment:?}");
        }
    }

    #[test]
    fn interpolate_text_nodes_fills_placeholders_only_in_text() {
        let values = Values::new().var("path", "/tmp/x");
        let rich = parse("at <path>{{path}}</path> {{other}}").interpolate_text_nodes(&values);
        assert_eq!(
            rich.nodes(),
            &[
                text("at "),
                element(InlineTag::Path, vec![text("/tmp/x")]),
                text(" {{other}}"),
            ]
        );
    }
}
