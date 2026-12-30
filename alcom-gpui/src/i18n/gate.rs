/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! The key-completeness + structure gate for the nine locale files
//! (ticket #011).
//!
//! The gate answers one question for CI: *does a proposed change to
//! `vrc-get-gui/locales/` keep all nine languages structurally sound and
//! exactly as complete as they are today?* It fails on:
//!
//! - a file that is not parseable JSON5, or violates the locale-file
//!   contract (top-level shape, duplicate/empty keys, non-string values —
//!   [`Locale::parse`] enforces these);
//! - a broken placeholder: empty, carrying a format separator `,` or an
//!   unescape prefix `-`, spanning a newline (it would never interpolate),
//!   or nesting `$t(` — none of which the runtime supports;
//! - tag markup outside the vocabulary, unbalanced/unclosed tags, stray
//!   closers, self-closing non-`<br>` tags, or unquoted/foreign attributes;
//! - half plural pairs (`_one` without `_other`) and `_zero` keys;
//! - **new drift** against `en` (missing families, extra families, or a
//!   placeholder union that differs) that [`KNOWN_DRIFT`] does not list;
//! - **stale drift** — a listed entry that no longer matches reality;
//! - a missing locale file, or `en` itself listed in the drift ledger.
//!
//! Drift is compared per *family*: a key with a trailing `_one`/`_other`
//! contributes its suffix-stripped base, so a partially translated plural
//! family counts as one drift unit. This mirrors the ledger's generator.
//!
//! The ledger ([`KNOWN_DRIFT_TEXT`]) is the frozen, measured drift of the
//! shipped locale files against `en` — the old UI tolerates it at runtime by
//! falling back to English. Editing a locale file therefore requires either
//! fixing the drift or recording it here deliberately; a recorded entry that
//! stops matching reality is itself an error, so the ledger cannot rot.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::Path;

use serde::Deserialize;

use crate::i18n::{Language, Locale};

/// The measured drift of the shipped locale files (generated 2026-12-15
/// against `en`; see the file's own header for provenance and rules).
const KNOWN_DRIFT_TEXT: &str = include_str!("known_drift.json5");

/// The tag vocabulary locale strings may use. `br`, `b`, `i`, `code` are the
/// old UI's `transKeepBasicHtmlNodesFor`; `ExternalLink` is what `VGTrans`
/// registers. `path`, `l`, and `strong` appear in locale strings but belong
/// to neither list — the new UI maps each to a styled span.
const TAG_VOCABULARY: [&str; 8] = [
    "br",
    "b",
    "i",
    "code",
    "path",
    "l",
    "ExternalLink",
    "strong",
];

/// The only void tag: `<br>` never stacks and may self-close.
const VOID_TAG: &str = "br";

/// Plural suffixes the half-pair rule recognizes.
const PLURAL_SUFFIXES: [&str; 6] = ["_one", "_other", "_zero", "_two", "_few", "_many"];

/// One gate violation. Collected in bulk so a PR sees everything at once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GateError {
    /// The file is not valid JSON5, or breaks the locale-file contract.
    Parse { language: Language, message: String },
    /// A `{{placeholder}}` the runtime cannot interpolate.
    PlaceholderSyntax {
        language: Language,
        key: String,
        message: String,
    },
    /// Tag markup outside the vocabulary.
    UnknownTag {
        language: Language,
        key: String,
        tag: String,
    },
    /// Malformed, unbalanced, unclosed, or wrongly attributed tag markup.
    TagSyntax {
        language: Language,
        key: String,
        message: String,
    },
    /// A plural family with `_one` but no `_other`, or a `_zero` key.
    HalfPluralPair { language: Language, family: String },
    /// A key family `en` has but this locale does not (translate or record).
    MissingKey { language: Language, family: String },
    /// A key family this locale has but `en` does not (stale or dead).
    ExtraKey { language: Language, family: String },
    /// The family's placeholder union differs from `en`'s.
    VariableMismatch {
        language: Language,
        family: String,
        en: Vec<String>,
        locale: Vec<String>,
    },
    /// The drift ledger lists something that no longer matches reality.
    StaleDriftEntry {
        language: Language,
        section: DriftSection,
        family: String,
    },
    /// A locale file is absent from the checked directory.
    MissingLocaleFile { language: Language },
    /// The reference language `en` was listed in a drift section.
    ReferenceLanguageListed { section: DriftSection },
}

/// Which section of the drift ledger an error refers to. The type doubles
/// as the ledger's JSON key names (`name()`), so messages and the ledger
/// cannot drift apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DriftSection {
    Missing,
    Extra,
    Variables,
}

impl DriftSection {
    /// The ledger's JSON key — also the word used in error messages.
    fn name(self) -> &'static str {
        match self {
            Self::Missing => "missing",
            Self::Extra => "extra",
            Self::Variables => "variables",
        }
    }

    /// All three sections, in ledger order.
    const ALL: [Self; 3] = [Self::Missing, Self::Extra, Self::Variables];
}

impl fmt::Display for GateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GateError::Parse { language, message } => {
                write!(f, "{}.json5: {message}", language.code())
            }
            GateError::PlaceholderSyntax {
                language,
                key,
                message,
            } => {
                write!(f, "{}.json5 [{key}]: {message}", language.code())
            }
            GateError::UnknownTag { language, key, tag } => {
                write!(
                    f,
                    "{}.json5 [{key}]: unknown tag <{tag}> (vocabulary: {})",
                    language.code(),
                    TAG_VOCABULARY.join(", ")
                )
            }
            GateError::TagSyntax {
                language,
                key,
                message,
            } => {
                write!(f, "{}.json5 [{key}]: {message}", language.code())
            }
            GateError::HalfPluralPair { language, family } => {
                write!(
                    f,
                    "{}.json5: plural family '{family}' must pair '_one' with '_other' and must not use '_zero'",
                    language.code()
                )
            }
            GateError::MissingKey { language, family } => {
                write!(
                    f,
                    "{}.json5: family '{family}' is present in en but missing here \
                     (translate it, or record the drift in known_drift.json5)",
                    language.code()
                )
            }
            GateError::ExtraKey { language, family } => {
                write!(
                    f,
                    "{}.json5: family '{family}' is not present in en \
                     (stale or dead — remove it, or record the drift in known_drift.json5)",
                    language.code()
                )
            }
            GateError::VariableMismatch {
                language,
                family,
                en,
                locale,
            } => {
                write!(
                    f,
                    "{}.json5: family '{family}' placeholders differ from en \
                     (en: [{}], locale: [{}]) — fix them, or record the drift in known_drift.json5",
                    language.code(),
                    en.join(", "),
                    locale.join(", ")
                )
            }
            GateError::StaleDriftEntry {
                language,
                section,
                family,
            } => {
                write!(
                    f,
                    "known_drift.json5: the '{}' entry for {} family '{family}' \
                     no longer matches reality (the drift was fixed — remove the entry)",
                    section.name(),
                    language.code()
                )
            }
            GateError::MissingLocaleFile { language } => {
                write!(f, "{}.json5 is missing", language.code())
            }
            GateError::ReferenceLanguageListed { section } => {
                write!(
                    f,
                    "known_drift.json5: '{}' must not list '{}' \
                     (the reference language has no drift against itself)",
                    section.name(),
                    Language::En.code()
                )
            }
        }
    }
}

impl std::error::Error for GateError {}

/// The known-drift ledger: `section → language → families`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct KnownDrift {
    #[serde(default)]
    missing: BTreeMap<Language, Vec<String>>,
    #[serde(default)]
    extra: BTreeMap<Language, Vec<String>>,
    #[serde(default)]
    variables: BTreeMap<Language, Vec<String>>,
}

impl KnownDrift {
    /// Parses the embedded ledger. Panics only if the committed ledger file
    /// itself is malformed — the tests catch that before CI does.
    fn embedded() -> Self {
        use serde::Deserialize as _;
        Self::deserialize(&mut json5::Deserializer::from_str(KNOWN_DRIFT_TEXT))
            .expect("the embedded known_drift.json5 must parse")
    }

    fn listed(&self, section: DriftSection, language: Language) -> Option<&[String]> {
        let map: &BTreeMap<Language, Vec<String>> = match section {
            DriftSection::Missing => &self.missing,
            DriftSection::Extra => &self.extra,
            DriftSection::Variables => &self.variables,
        };
        map.get(&language).map(Vec::as_slice)
    }
}

/// Runs the full gate over nine raw locale-file texts.
pub(crate) fn check(
    locales: &BTreeMap<Language, String>,
    known: &KnownDrift,
) -> Result<(), Vec<GateError>> {
    let mut errors: Vec<GateError> = Vec::new();

    // Every locale file must be present.
    for language in Language::ALL {
        if !locales.contains_key(&language) {
            errors.push(GateError::MissingLocaleFile { language });
        }
    }
    if !errors.is_empty() {
        return Err(errors);
    }

    // Parse + per-string structure checks, collecting families and
    // placeholder unions for the drift comparison.
    let mut families: BTreeMap<Language, BTreeSet<String>> = BTreeMap::new();
    let mut family_vars: BTreeMap<Language, BTreeMap<String, BTreeSet<String>>> = BTreeMap::new();
    for language in Language::ALL {
        let locale = match Locale::parse(language, &locales[&language]) {
            Ok(locale) => locale,
            Err(error) => {
                errors.push(GateError::Parse {
                    language,
                    message: error.message,
                });
                continue;
            }
        };

        // Half-pair bookkeeping: family → suffixes seen.
        let mut suffixes: BTreeMap<String, BTreeSet<&str>> = BTreeMap::new();
        for (key, value) in locale.entries() {
            check_placeholders(language, key, value, &mut errors);
            check_tags(language, key, value, &mut errors);
            if let Some(suffix) = plural_suffix(key) {
                // The half-pair family strips ANY plural suffix (like the
                // ledger generator), not just `_one`/`_other`.
                let base = &key[..key.len() - suffix.len()];
                suffixes.entry(base.to_string()).or_default().insert(suffix);
            }
            let family = family_of(key);
            families.entry(language).or_default().insert(family.clone());
            family_vars
                .entry(language)
                .or_default()
                .entry(family)
                .or_default()
                .extend(placeholder_vars(value));
        }
        for (family, seen) in suffixes {
            let has_one = seen.contains("_one");
            let has_other = seen.contains("_other");
            let has_zero = seen.contains("_zero");
            if (has_one && !has_other) || has_zero {
                errors.push(GateError::HalfPluralPair {
                    language,
                    family: family.clone(),
                });
            }
        }
    }
    if !errors.is_empty() {
        // Drift comparison on half-parsed files would only add noise.
        return Err(errors);
    }

    // Drift against the reference language.
    let en_families = &families[&Language::En];
    for language in Language::ALL {
        if language == Language::En {
            continue;
        }
        let lang_families = &families[&language];

        let missing: Vec<String> = en_families.difference(lang_families).cloned().collect();
        let extra: Vec<String> = lang_families.difference(en_families).cloned().collect();
        compare_section(
            &mut errors,
            known,
            language,
            DriftSection::Missing,
            &missing,
        );
        compare_section(&mut errors, known, language, DriftSection::Extra, &extra);

        // Placeholder unions, for families both languages have.
        let lang_vars = family_vars.get(&language);
        let mut mismatches: Vec<(String, Vec<String>, Vec<String>)> = Vec::new();
        for family in en_families.intersection(lang_families) {
            let en_set: BTreeSet<String> = family_vars[&Language::En]
                .get(family)
                .cloned()
                .unwrap_or_default();
            let lang_set: BTreeSet<String> = lang_vars
                .and_then(|map| map.get(family))
                .cloned()
                .unwrap_or_default();
            if en_set != lang_set {
                mismatches.push((
                    family.clone(),
                    en_set.into_iter().collect(),
                    lang_set.into_iter().collect(),
                ));
            }
        }
        let known_vars: Vec<&String> = known
            .listed(DriftSection::Variables, language)
            .unwrap_or_default()
            .iter()
            .collect();
        for (family, en_vars, lang_var_list) in &mismatches {
            if !known_vars.contains(&family) {
                errors.push(GateError::VariableMismatch {
                    language,
                    family: family.clone(),
                    en: en_vars.clone(),
                    locale: lang_var_list.clone(),
                });
            }
        }
        for family in known_vars {
            if !mismatches.iter().any(|(f, _, _)| f == family) {
                errors.push(GateError::StaleDriftEntry {
                    language,
                    section: DriftSection::Variables,
                    family: family.clone(),
                });
            }
        }
    }

    // `en` is the reference: it must never appear in the ledger.
    for section in DriftSection::ALL {
        if known.listed(section, Language::En).is_some() {
            errors.push(GateError::ReferenceLanguageListed { section });
        }
    }

    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

/// Compares a computed drift list against the ledger: unlisted → error,
/// listed-but-not-computed → stale entry.
fn compare_section(
    errors: &mut Vec<GateError>,
    known: &KnownDrift,
    language: Language,
    section: DriftSection,
    computed: &[String],
) {
    let listed: &[String] = known.listed(section, language).unwrap_or(&[]);
    for family in computed {
        if !listed.contains(family) {
            match section {
                DriftSection::Missing => errors.push(GateError::MissingKey {
                    language,
                    family: family.clone(),
                }),
                DriftSection::Extra => errors.push(GateError::ExtraKey {
                    language,
                    family: family.clone(),
                }),
                // `variables` drift is compared elsewhere, never here.
                DriftSection::Variables => {}
            }
        }
    }
    for family in listed {
        if !computed.contains(family) {
            errors.push(GateError::StaleDriftEntry {
                language,
                section,
                family: family.clone(),
            });
        }
    }
}

/// Reads the nine `<code>.json5` files from `dir` and gates them against
/// the embedded drift ledger. This is what CI runs.
pub fn check_directory(dir: &Path) -> Result<(), Vec<GateError>> {
    let mut locales = BTreeMap::new();
    for language in Language::ALL {
        let path = dir.join(format!("{}.json5", language.code()));
        match std::fs::read_to_string(&path) {
            Ok(text) => {
                locales.insert(language, text);
            }
            Err(_) => {
                // `check` reports the missing file.
            }
        }
    }
    check(&locales, &KnownDrift::embedded())
}

/// The drift family of a key: strip a trailing `_one` (first) or `_other`,
/// exactly like the ledger's generator.
fn family_of(key: &str) -> String {
    if let Some(base) = key.strip_suffix("_one") {
        return base.to_string();
    }
    if let Some(base) = key.strip_suffix("_other") {
        return base.to_string();
    }
    key.to_string()
}

fn plural_suffix(key: &str) -> Option<&'static str> {
    PLURAL_SUFFIXES
        .iter()
        .copied()
        .find(|suffix| key.ends_with(suffix))
}

/// Checks one value's `{{placeholder}}` usage (strict: only what the
/// runtime can actually interpolate).
fn check_placeholders(language: Language, key: &str, value: &str, errors: &mut Vec<GateError>) {
    let mut fail = |message: String| {
        errors.push(GateError::PlaceholderSyntax {
            language,
            key: key.to_string(),
            message,
        });
    };
    if value.contains("$t(") {
        fail("nesting '$t(' is not supported".into());
    }

    // Consume every interpolatable placeholder; whatever is left must not
    // contain stray `{{` / `}}` (a `{{...}}` spanning a newline never
    // interpolates, so it is reported as unmatched rather than consumed).
    let chars: Vec<char> = value.chars().collect();
    let mut consumed = vec![false; chars.len()];
    let mut index = 0;
    while index < chars.len() {
        if chars[index] == '{'
            && chars.get(index + 1) == Some(&'{')
            && let Some((inner, end)) = super::match_placeholder(&chars, index)
        {
            let raw: String = inner.iter().collect();
            let name = raw.trim();
            if name.is_empty() {
                fail("empty placeholder '{{}}'".into());
            }
            if name.contains(',') {
                fail(format!(
                    "format separator ',' in placeholder '{{{{{raw}}}}}'"
                ));
            }
            if raw.starts_with('-') {
                fail(format!("unescape prefix '-{{{{{raw}}}}}' is not supported"));
            }
            for slot in &mut consumed[index..end] {
                *slot = true;
            }
            index = end;
            continue;
        }
        index += 1;
    }
    let residual: String = chars
        .iter()
        .enumerate()
        .filter(|(i, _)| !consumed[*i])
        .map(|(_, c)| *c)
        .collect();
    if residual.contains("{{") {
        fail("unmatched '{{' (a placeholder must close on the same line)".into());
    }
    if residual.contains("}}") {
        fail("unmatched '}}'".into());
    }
}

/// Placeholder variable names in a value, extracted exactly like the drift
/// ledger's generator: the regex `\{\{\s*([^}]*?)\s*\}\}` scanned left to
/// right, each capture trimmed. (Unlike interpolation, the inner may not
/// contain `}` and newlines are fine.)
fn placeholder_vars(value: &str) -> Vec<String> {
    let chars: Vec<char> = value.chars().collect();
    let mut names = Vec::new();
    let mut index = 0;
    while index + 1 < chars.len() {
        if chars[index] == '{'
            && chars[index + 1] == '{'
            && let Some((name, end)) = match_var_pattern(&chars, index)
        {
            names.push(name);
            index = end;
            continue;
        }
        index += 1;
    }
    names
}

/// Simulates `/\{\{\s*([^}]*?)\s*\}\}/` anchored at `start` (which must be
/// `{{`): greedy leading whitespace, lazy `}`-free capture, greedy trailing
/// whitespace, `}}`. Returns the trimmed capture and the index after the
/// match, or `None` when the pattern cannot match here.
fn match_var_pattern(chars: &[char], start: usize) -> Option<(String, usize)> {
    let length = chars.len();
    let mut leading = 0;
    loop {
        let capture_start = start + 2 + leading;
        let mut capture = 0;
        loop {
            // Greedy trailing whitespace, then `}}`.
            let mut probe = capture_start + capture;
            while probe < length && chars[probe].is_whitespace() {
                probe += 1;
            }
            if probe + 1 < length && chars[probe] == '}' && chars[probe + 1] == '}' {
                let name: String = chars[capture_start..capture_start + capture]
                    .iter()
                    .collect();
                return Some((name.trim().to_string(), probe + 2));
            }
            // Grow the lazy capture by one non-`}` character.
            if capture_start + capture >= length || chars[capture_start + capture] == '}' {
                break;
            }
            capture += 1;
        }
        // Capture exhausted: give back one leading-whitespace character and
        // retry, like the regex engine's backtracking.
        if leading == 0 {
            return None;
        }
        leading -= 1;
    }
}

/// Checks one value's tag markup against the vocabulary and balance rules.
/// Strict: unlike the lenient runtime parser, the gate rejects everything a
/// locale string must not contain.
fn check_tags(language: Language, key: &str, value: &str, errors: &mut Vec<GateError>) {
    // Errors collect locally: the macro below and the direct `UnknownTag`
    // pushes both feed `found`; `errors` is only touched at the end.
    let mut found: Vec<GateError> = Vec::new();
    // A macro rather than a closure: a closure would keep `found` mutably
    // borrowed, conflicting with the direct pushes below.
    macro_rules! fail {
        ($message:expr) => {
            found.push(GateError::TagSyntax {
                language,
                key: key.to_string(),
                message: $message,
            });
        };
    }
    let chars: Vec<char> = value.chars().collect();
    let mut stack: Vec<String> = Vec::new();
    let mut index = 0;
    while index < chars.len() {
        if chars[index] != '<' {
            index += 1;
            continue;
        }
        let next = chars.get(index + 1).copied();
        match next {
            Some('/') => {
                // `</name \s*>` — nothing else is a valid closer.
                let mut probe = index + 2;
                if probe >= chars.len() || !chars[probe].is_ascii_alphabetic() {
                    fail!(format!(
                        "malformed close tag near offset {index}: '{}'",
                        snippet(&chars, index)
                    ));
                    index += 1;
                    continue;
                }
                let name_start = probe;
                while probe < chars.len() && chars[probe].is_ascii_alphanumeric() {
                    probe += 1;
                }
                let name: String = chars[name_start..probe].iter().collect();
                while probe < chars.len() && chars[probe].is_whitespace() {
                    probe += 1;
                }
                if probe >= chars.len() || chars[probe] != '>' {
                    fail!(format!(
                        "malformed close tag near offset {index}: '{}'",
                        snippet(&chars, index)
                    ));
                    index += 1;
                    continue;
                }
                if !TAG_VOCABULARY.contains(&name.as_str()) {
                    found.push(GateError::UnknownTag {
                        language,
                        key: key.to_string(),
                        tag: format!("/{name}"),
                    });
                }
                let top = stack.pop();
                if top.as_deref() != Some(name.as_str()) {
                    fail!(format!(
                        "unbalanced close </{name}> (innermost open tag is {:?})",
                        top
                    ));
                }
                index = probe + 1;
            }
            Some(c) if c.is_ascii_alphabetic() => {
                // `<name attrs>` / `<name attrs/>`; attrs: only `href='...'`
                // / `href="..."` tokens, everything else is unparseable.
                let mut probe = index + 1;
                let name_start = probe;
                while probe < chars.len() && chars[probe].is_ascii_alphanumeric() {
                    probe += 1;
                }
                let name: String = chars[name_start..probe].iter().collect();
                let mut attrs: Vec<(String, String)> = Vec::new();
                let mut malformed = false;
                loop {
                    // Whitespace-separated `name\s*=\s*'quoted'` tokens.
                    let mut scan = probe;
                    while scan < chars.len() && chars[scan].is_whitespace() {
                        scan += 1;
                    }
                    if scan >= chars.len() {
                        malformed = true;
                        break;
                    }
                    if chars[scan] == '>'
                        || (chars[scan] == '/' && chars.get(scan + 1) == Some(&'>'))
                    {
                        probe = scan;
                        break;
                    }
                    // Attribute name.
                    let attr_start = scan;
                    if !chars[scan].is_ascii_alphabetic()
                        && chars[scan] != '_'
                        && chars[scan] != ':'
                    {
                        malformed = true;
                        break;
                    }
                    scan += 1;
                    while scan < chars.len()
                        && (chars[scan].is_ascii_alphanumeric()
                            || chars[scan] == '_'
                            || chars[scan] == ':'
                            || chars[scan] == '.'
                            || chars[scan] == '-')
                    {
                        scan += 1;
                    }
                    let attr_name: String = chars[attr_start..scan].iter().collect();
                    while scan < chars.len() && chars[scan].is_whitespace() {
                        scan += 1;
                    }
                    if scan >= chars.len() || chars[scan] != '=' {
                        malformed = true;
                        break;
                    }
                    scan += 1;
                    while scan < chars.len() && chars[scan].is_whitespace() {
                        scan += 1;
                    }
                    if scan >= chars.len() || (chars[scan] != '\'' && chars[scan] != '"') {
                        malformed = true;
                        break;
                    }
                    let quote = chars[scan];
                    scan += 1;
                    let value_start = scan;
                    while scan < chars.len() && chars[scan] != quote {
                        scan += 1;
                    }
                    if scan >= chars.len() {
                        malformed = true;
                        break;
                    }
                    attrs.push((attr_name, chars[value_start..scan].iter().collect()));
                    probe = scan + 1;
                }
                if malformed {
                    fail!(format!(
                        "unparseable tag near offset {index}: '{}'",
                        snippet(&chars, index)
                    ));
                    index += 1;
                    continue;
                }
                // `probe` sits at the tag's trailing whitespace; find `/` and `>`.
                let mut scan = probe;
                while scan < chars.len() && chars[scan].is_whitespace() {
                    scan += 1;
                }
                let self_closing = scan < chars.len() && chars[scan] == '/';
                if self_closing {
                    scan += 1;
                    while scan < chars.len() && chars[scan].is_whitespace() {
                        scan += 1;
                    }
                }
                if scan >= chars.len() || chars[scan] != '>' {
                    fail!(format!(
                        "unparseable tag near offset {index}: '{}'",
                        snippet(&chars, index)
                    ));
                    index += 1;
                    continue;
                }
                if !TAG_VOCABULARY.contains(&name.as_str()) {
                    found.push(GateError::UnknownTag {
                        language,
                        key: key.to_string(),
                        tag: name.clone(),
                    });
                }
                for (attr_name, _) in &attrs {
                    if attr_name != "href" {
                        fail!(format!(
                            "attribute '{attr_name}' on <{name}> (only href is allowed)"
                        ));
                    }
                }
                if name != "ExternalLink" && attrs.iter().any(|(attr_name, _)| attr_name == "href")
                {
                    // href belongs to `<ExternalLink>` only; every other tag
                    // carrying it is a mistake the runtime would silently drop.
                    fail!(format!(
                        "attribute 'href' on <{name}> (only <ExternalLink> takes href)"
                    ));
                }
                if self_closing && name != VOID_TAG {
                    fail!(format!(
                        "self-closing non-void tag <{name}/> (only <br> may self-close)"
                    ));
                }
                if !self_closing && name != VOID_TAG {
                    stack.push(name);
                }
                index = scan + 1;
            }
            _ => {
                // A lone `<` is text (the runtime treats it as such).
                index += 1;
            }
        }
    }
    for open in stack {
        fail!(format!("unclosed tag <{open}>"));
    }
    errors.extend(found);
}

/// Up to 24 characters of context around an offset, for error messages.
fn snippet(chars: &[char], index: usize) -> String {
    chars[index..chars.len().min(index + 24)].iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The nine languages as an empty-but-valid ledger input helper.
    fn valid_locales() -> BTreeMap<Language, String> {
        // A minimal but complete set: every language has the same two keys.
        let mut locales = BTreeMap::new();
        for language in Language::ALL {
            locales.insert(
                language,
                format!(
                    "{{ translation: {{ 'a:b': 'v {code}', 'c_one': '{code} one', 'c_other': '{code} others' }} }}",
                    code = language.code()
                ),
            );
        }
        locales
    }

    fn empty_ledger() -> KnownDrift {
        KnownDrift::default()
    }

    /// Parses a test ledger (JSON5, like the committed one).
    fn ledger(text: &str) -> KnownDrift {
        use serde::Deserialize as _;
        KnownDrift::deserialize(&mut json5::Deserializer::from_str(text))
            .expect("test ledger parses")
    }

    #[test]
    fn complete_identical_locales_pass() {
        let locales = valid_locales();
        assert_eq!(check(&locales, &empty_ledger()), Ok(()));
    }

    #[test]
    fn broken_json_reports_parse_error() {
        let mut locales = valid_locales();
        locales.insert(Language::Ja, "{ translation: ".into());
        let errors = check(&locales, &empty_ledger()).unwrap_err();
        assert!(errors.iter().any(|error| matches!(
            error,
            GateError::Parse {
                language: Language::Ja,
                ..
            }
        )));
    }

    #[test]
    fn missing_locale_file_is_reported() {
        let mut locales = valid_locales();
        locales.remove(&Language::Ko);
        let errors = check(&locales, &empty_ledger()).unwrap_err();
        assert!(errors.contains(&GateError::MissingLocaleFile {
            language: Language::Ko
        }));
    }

    #[test]
    fn broken_placeholders_are_rejected() {
        let cases = [
            ("{{}}", "empty"),
            ("{{ msg, format }}", "comma"),
            ("{{-msg}}", "unescape"),
            ("{{msg}} extra {{", "stray open"),
            ("text }}", "stray close"),
            ("$t(other:key)", "nesting"),
        ];
        for (value, label) in cases {
            let mut locales = valid_locales();
            locales.insert(
                Language::Es,
                format!("{{ translation: {{ 'a:b': '{value}' }} }}"),
            );
            // es now lacks c_one/c_other families too; keep the assertion
            // focused on the placeholder errors only.
            let errors = check(&locales, &empty_ledger()).unwrap_err();
            assert!(
                errors.iter().any(|error| matches!(
                    error,
                    GateError::PlaceholderSyntax {
                        language: Language::Es,
                        ..
                    }
                )),
                "{label}: expected a placeholder error in {errors:?}"
            );
        }
        // A placeholder spanning a newline never interpolates.
        let mut locales = valid_locales();
        locales.insert(
            Language::Es,
            "{ translation: { 'a:b': '{{msg\\nhere}}' } }".into(),
        );
        let errors = check(&locales, &empty_ledger()).unwrap_err();
        assert!(errors.iter().any(|error| matches!(
            error,
            GateError::PlaceholderSyntax { language: Language::Es, message, .. } if message.contains("unmatched")
        )));
    }

    #[test]
    fn tag_violations_are_rejected() {
        type TagCase = (&'static str, &'static str, fn(&GateError) -> bool);
        let cases: [TagCase; 8] = [
            (
                "<foo>x</foo>",
                "unknown",
                |e| matches!(e, GateError::UnknownTag { tag, .. } if tag == "foo"),
            ),
            (
                "<b>x",
                "unclosed",
                |e| matches!(e, GateError::TagSyntax { message, .. } if message.contains("unclosed")),
            ),
            (
                "x</b>",
                "stray close",
                |e| matches!(e, GateError::TagSyntax { message, .. } if message.contains("unbalanced")),
            ),
            ("<b>x</b>y</b>", "extra close", |e| {
                matches!(e, GateError::TagSyntax { .. })
            }),
            (
                "<b/>x",
                "self-closing non-void",
                |e| matches!(e, GateError::TagSyntax { message, .. } if message.contains("self-closing")),
            ),
            (
                "<b class=\"x\">y</b>",
                "foreign attr",
                |e| matches!(e, GateError::TagSyntax { message, .. } if message.contains("attribute")),
            ),
            (
                "<ExternalLink href=x>y</ExternalLink>",
                "unquoted attr",
                |e| matches!(e, GateError::TagSyntax { message, .. } if message.contains("unparseable")),
            ),
            (
                "<b>open <i>two",
                "nested unclosed",
                |e| matches!(e, GateError::TagSyntax { message, .. } if message.contains("unclosed tag <i>")),
            ),
        ];
        for (value, label, predicate) in cases {
            let mut locales = valid_locales();
            locales.insert(
                Language::Es,
                format!("{{ translation: {{ 'a:b': '{value}' }} }}"),
            );
            let errors = check(&locales, &empty_ledger()).unwrap_err();
            assert!(
                errors.iter().any(predicate),
                "{label}: expected {label} tag error in {errors:?}"
            );
        }
    }

    #[test]
    fn valid_markup_passes() {
        let mut locales = valid_locales();
        locales.insert(
            Language::Es,
            "{ translation: { 'a:b': '<b>x</b> <i>y</i><br/><code>z</code><path>/p</path><l>h</l><ExternalLink href=\"https://x/\">e</ExternalLink><strong>s</strong>' } }".into(),
        );
        // es lacks c_one/c_other now — list them or assert only on tags:
        let errors = check(&locales, &empty_ledger()).unwrap_err();
        assert!(
            errors.iter().all(|error| !matches!(
                error,
                GateError::TagSyntax { .. } | GateError::UnknownTag { .. }
            )),
            "valid markup flagged: {errors:?}"
        );
    }

    #[test]
    fn half_plural_pairs_and_zero_are_rejected() {
        let mut locales = valid_locales();
        locales.insert(
            Language::Es,
            "{ translation: { 'a:b': 'v', 'd_one': 'x', 'e_zero': 'y', 'e_other': 'z' } }".into(),
        );
        let errors = check(&locales, &empty_ledger()).unwrap_err();
        let families: Vec<&str> = errors
            .iter()
            .filter_map(|error| match error {
                GateError::HalfPluralPair { family, .. } => Some(family.as_str()),
                _ => None,
            })
            .collect();
        assert!(families.contains(&"d"), "{errors:?}");
        assert!(families.contains(&"e"), "{errors:?}");
    }

    #[test]
    fn new_drift_fails_and_listed_drift_passes() {
        // es missing the c family entirely.
        let mut locales = valid_locales();
        locales.insert(Language::Es, "{ translation: { 'a:b': 'v' } }".into());
        let errors = check(&locales, &empty_ledger()).unwrap_err();
        assert!(errors.iter().any(|error| *error
            == GateError::MissingKey {
                language: Language::Es,
                family: "c".into()
            }));

        // The same drift passes once recorded in the ledger.
        let known = ledger("{ 'missing': { 'es': ['c'] } }");
        assert_eq!(check(&locales, &known), Ok(()));
    }

    #[test]
    fn extra_and_variable_drift_are_compared() {
        let mut locales = valid_locales();
        // es adds a family en does not have, and drops a placeholder.
        locales.insert(
            Language::Es,
            "{ translation: { 'a:b': 'v', 'c_one': 'x', 'c_other': 'y', 'zz': 'z {{gone}}' } }"
                .into(),
        );
        let errors = check(&locales, &empty_ledger()).unwrap_err();
        assert!(errors.iter().any(|error| *error
            == GateError::ExtraKey {
                language: Language::Es,
                family: "zz".into()
            }));
        // `a:b` in en has no placeholder either — wait, en's `a:b` is `v en`
        // with none, es's is `v` with none: no mismatch. The `zz` family is
        // extra, so its variables are not compared. Instead check a real
        // variable drift: en `a:b` gets a placeholder es does not have.
        assert!(
            !errors
                .iter()
                .any(|error| matches!(error, GateError::VariableMismatch { .. })),
            "unexpected variable mismatch: {errors:?}"
        );

        let mut locales = valid_locales();
        locales.insert(Language::En, "{ translation: { 'a:b': '{{x}} and {{y}}', 'c_one': 'en one', 'c_other': 'en others' } }".into());
        locales.insert(
            Language::Es,
            "{ translation: { 'a:b': 'v {{x}}', 'c_one': 'es one', 'c_other': 'es others' } }"
                .into(),
        );
        let errors = check(&locales, &empty_ledger()).unwrap_err();
        assert!(errors.iter().any(|error| matches!(
            error,
            GateError::VariableMismatch { language: Language::Es, family, en, locale }
                if family == "a:b" && en == &vec!["x".to_string(), "y".to_string()] && locale == &vec!["x".to_string()]
        )), "{errors:?}");
    }

    #[test]
    fn stale_ledger_entries_fail() {
        let locales = valid_locales();
        let known = ledger(
            "{ 'missing': { 'de': ['not-a-family'] }, 'extra': { 'fr': ['also-not'] }, 'variables': { 'ja': ['third'] } }",
        );
        let errors = check(&locales, &known).unwrap_err();
        assert_eq!(errors.len(), 3);
        assert!(errors.iter().any(|error| matches!(
            error,
            GateError::StaleDriftEntry {
                language: Language::De,
                section: DriftSection::Missing,
                ..
            }
        )));
        assert!(errors.iter().any(|error| matches!(
            error,
            GateError::StaleDriftEntry {
                language: Language::Fr,
                section: DriftSection::Extra,
                ..
            }
        )));
        assert!(errors.iter().any(|error| matches!(
            error,
            GateError::StaleDriftEntry {
                language: Language::Ja,
                section: DriftSection::Variables,
                ..
            }
        )));
    }

    #[test]
    fn listing_en_is_rejected() {
        let locales = valid_locales();
        let known = ledger("{ 'missing': { 'en': ['x'] } }");
        let errors = check(&locales, &known).unwrap_err();
        assert!(errors.iter().any(|error| {
            *error
                == GateError::ReferenceLanguageListed {
                    section: DriftSection::Missing,
                }
        }));
    }

    #[test]
    fn unknown_ledger_sections_are_rejected() {
        use serde::Deserialize as _;
        assert!(
            KnownDrift::deserialize(&mut json5::Deserializer::from_str("{ 'nope': {} }")).is_err()
        );
    }

    #[test]
    fn placeholder_vars_mirror_the_ledger_generator() {
        // Same regex semantics as drift.mjs: inner excludes `}`, whitespace
        // trimmed, newlines allowed.
        assert_eq!(placeholder_vars("{{count}} day ago"), ["count"]);
        assert_eq!(placeholder_vars("{{ msg }} and {{path}}"), ["msg", "path"]);
        // Inner may not contain `}`: no match, nothing extracted.
        assert_eq!(placeholder_vars("{{a}b}}"), Vec::<String>::new());
        // Newlines are fine here (unlike interpolation).
        assert_eq!(placeholder_vars("{{a\nb}}"), ["a\nb".trim()]);
    }

    #[test]
    fn repo_locales_pass_the_gate() {
        // The shipped, frozen locale files must pass against the committed
        // ledger — this is the check CI runs (ticket #011).
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../vrc-get-gui/locales");
        match check_directory(&dir) {
            Ok(()) => {}
            Err(errors) => panic!(
                "the repo's locale files must pass the gate:\n{}",
                errors
                    .iter()
                    .map(|error| error.to_string())
                    .collect::<Vec<_>>()
                    .join("\n")
            ),
        }
    }

    #[test]
    fn check_directory_catches_a_broken_copy() {
        // A temp copy of the repo locales with one deliberate break must
        // fail — the gate reads from the directory, not the embedded files.
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("../vrc-get-gui/locales");
        let dir = std::env::temp_dir().join(format!(
            "alcom-i18n-gate-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("time")
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).expect("temp dir");
        for language in Language::ALL {
            std::fs::copy(
                src.join(format!("{}.json5", language.code())),
                dir.join(format!("{}.json5", language.code())),
            )
            .expect("copy locale");
        }
        // Unmodified: passes.
        assert!(check_directory(&dir).is_ok(), "unmodified copy must pass");
        // Break es: replace the file with malformed JSON5 — the gate must
        // report a parse error for es. This is the deliberate broken-fixture
        // proof: a temp copy, never the repo's own files.
        let es_path = dir.join("es.json5");
        std::fs::write(&es_path, "{ translation: {").expect("write es");
        let errors = check_directory(&dir).unwrap_err();
        assert!(
            errors.iter().any(|error| matches!(
                error,
                GateError::Parse {
                    language: Language::Es,
                    ..
                }
            )),
            "{errors:?}"
        );
        std::fs::remove_dir_all(&dir).expect("cleanup");
    }
}
