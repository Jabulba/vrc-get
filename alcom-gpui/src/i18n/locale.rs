/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! Loading and parsing the nine embedded JSON5 locale files.
//!
//! Source-of-truth decision (ticket #011): the shipping web UI's locale files
//! (`vrc-get-gui/locales/*.json5`) are embedded **byte-identically** at compile
//! time via [`include_str!`] and reused unchanged — no reformatting, no
//! conversion, one source for both apps. The old UI keeps its own frozen copy;
//! when `vrc-get-gui` is deleted at cutover, the files move into this crate and
//! only the [`include_str!`] paths below change. Cargo tracks `include_str!`
//! dependencies, so editing a locale file rebuilds the crate.

use std::collections::BTreeMap;
use std::fmt;

use serde::de::{MapAccess, Visitor};
use serde::{Deserialize, Deserializer};

use crate::i18n::Language;

/// The canonical locale files: language → the file's exact text.
pub const EMBEDDED_LOCALES: &[(Language, &str)] = &[
    (
        Language::En,
        include_str!("../../../vrc-get-gui/locales/en.json5"),
    ),
    (
        Language::Es,
        include_str!("../../../vrc-get-gui/locales/es.json5"),
    ),
    (
        Language::De,
        include_str!("../../../vrc-get-gui/locales/de.json5"),
    ),
    (
        Language::Ja,
        include_str!("../../../vrc-get-gui/locales/ja.json5"),
    ),
    (
        Language::Ko,
        include_str!("../../../vrc-get-gui/locales/ko.json5"),
    ),
    (
        Language::Fr,
        include_str!("../../../vrc-get-gui/locales/fr.json5"),
    ),
    (
        Language::Ru,
        include_str!("../../../vrc-get-gui/locales/ru.json5"),
    ),
    (
        Language::ZhHans,
        include_str!("../../../vrc-get-gui/locales/zh_hans.json5"),
    ),
    (
        Language::ZhHant,
        include_str!("../../../vrc-get-gui/locales/zh_hant.json5"),
    ),
];

/// One language's flat key→string translation table.
#[derive(Debug, Clone)]
pub struct Locale {
    language: Language,
    entries: BTreeMap<String, String>,
}

impl Locale {
    pub fn language(&self) -> Language {
        self.language
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.entries.get(key).map(String::as_str)
    }

    pub fn entries(&self) -> &BTreeMap<String, String> {
        &self.entries
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Parses one locale file's JSON5 text.
    ///
    /// Rejects, with a [`LocaleErrorKind::Structure`] error: anything but a single
    /// `"translation"` top-level key, duplicate keys, empty keys, and
    /// non-string values. The old UI's i18next silently tolerates several of
    /// these (duplicate keys lose to the last writer); the gate exists to make
    /// them fail loudly instead.
    pub fn parse(language: Language, text: &str) -> Result<Self, LocaleError> {
        let entries = match Document::deserialize(&mut json5::Deserializer::from_str(text)) {
            Ok(entries) => entries.0,
            Err(error) => {
                // `code()` is `Some` only for JSON5 syntax errors; contract
                // violations raised by the visitors below are custom errors.
                let kind = if error.code().is_some() {
                    LocaleErrorKind::Json
                } else {
                    LocaleErrorKind::Structure
                };
                return Err(LocaleError::new(language, kind, error.to_string()));
            }
        };
        Ok(Self { language, entries })
    }
}

/// What went wrong while loading one locale file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocaleError {
    pub language: Language,
    pub kind: LocaleErrorKind,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocaleErrorKind {
    /// The file is not valid JSON5; the message includes the position.
    Json,
    /// Valid JSON5, but violating the locale-file contract (top-level shape,
    /// duplicate/empty keys, non-string values).
    Structure,
}

impl LocaleError {
    fn new(language: Language, kind: LocaleErrorKind, message: String) -> Self {
        Self {
            language,
            kind,
            message,
        }
    }
}

impl fmt::Display for LocaleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.json5: {}", self.language.code(), self.message)
    }
}

impl std::error::Error for LocaleError {}

/// A parsed document: the `"translation"` map.
#[derive(Debug, Clone)]
struct Document(BTreeMap<String, String>);

impl<'de> Deserialize<'de> for Document {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_map(DocumentVisitor)
    }
}

struct DocumentVisitor;

impl<'de> Visitor<'de> for DocumentVisitor {
    type Value = Document;

    fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter
            .write_str("a JSON object with a single \"translation\" key mapping strings to strings")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let mut translation: Option<BTreeMap<String, String>> = None;
        let mut unknown_keys: Vec<String> = Vec::new();
        while let Some(key) = map.next_key::<String>()? {
            if key == "translation" {
                if translation.is_some() {
                    return Err(serde::de::Error::custom(
                        "duplicate top-level \"translation\" key",
                    ));
                }
                translation = Some(map.next_value::<Entries>()?.0);
            } else {
                // Consume the value so the position of the offending key is
                // reported, then fail with the full list below.
                map.next_value::<serde_json::Value>()?;
                unknown_keys.push(key);
            }
        }
        let Some(entries) = translation else {
            return Err(serde::de::Error::custom(
                "missing top-level \"translation\" key",
            ));
        };
        if !unknown_keys.is_empty() {
            let quoted: Vec<String> = unknown_keys.iter().map(|key| format!("'{key}'")).collect();
            return Err(serde::de::Error::custom(format!(
                "unknown top-level key(s) {} (only \"translation\" is allowed)",
                quoted.join(", ")
            )));
        }
        Ok(Document(entries))
    }
}

/// The `"translation"` map itself: string→string, no duplicates, no empties.
#[derive(Debug, Clone)]
pub(super) struct Entries(pub(super) BTreeMap<String, String>);

impl<'de> Deserialize<'de> for Entries {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_map(EntriesVisitor)
    }
}

struct EntriesVisitor;

impl<'de> Visitor<'de> for EntriesVisitor {
    type Value = Entries;

    fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter.write_str("a JSON object mapping translation keys to strings")
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Self::Value, A::Error> {
        Ok(Entries(read_string_map(map)?))
    }
}

fn read_string_map<'a, A: MapAccess<'a>>(mut map: A) -> Result<BTreeMap<String, String>, A::Error> {
    let mut entries = BTreeMap::new();
    while let Some(key) = map.next_key::<String>()? {
        if key.is_empty() {
            return Err(serde::de::Error::custom("empty translation key"));
        }
        if entries.contains_key(&key) {
            return Err(serde::de::Error::custom(format!(
                "duplicate translation key '{key}'"
            )));
        }
        let value = map.next_value::<serde_json::Value>()?;
        match value {
            serde_json::Value::String(value) => {
                entries.insert(key, value);
            }
            other => {
                return Err(serde::de::Error::custom(format!(
                    "translation key '{key}' must map to a string, got {other}"
                )));
            }
        }
    }
    Ok(entries)
}

/// All nine locales, keyed by language.
#[derive(Debug, Clone)]
pub struct LocaleSet {
    locales: BTreeMap<Language, Locale>,
}

impl LocaleSet {
    /// Parses the embedded locale files. Fails on the first invalid file.
    pub fn embedded() -> Result<Self, LocaleError> {
        let mut locales = BTreeMap::new();
        for &(language, text) in EMBEDDED_LOCALES {
            locales.insert(language, Locale::parse(language, text)?);
        }
        Ok(Self { locales })
    }

    /// Use the shared translations first. Ship missing messages locally until
    /// the upstream catalogs provide them, including Russian plural forms.
    pub fn for_workspace() -> Result<Self, LocaleError> {
        let mut set = Self::embedded()?;
        for (language, json) in [
            (Language::Es, include_str!("native/shared/es.json")),
            (Language::Fr, include_str!("native/shared/fr.json")),
            (Language::Ko, include_str!("native/shared/ko.json")),
            (Language::Ru, include_str!("native/shared/ru.json")),
            (Language::ZhHant, include_str!("native/shared/zh_hant.json")),
        ] {
            let Entries(extra) = serde_json::from_str(json).map_err(|err| {
                LocaleError::new(language, LocaleErrorKind::Json, err.to_string())
            })?;
            let locale = set.locales.get_mut(&language).expect("embedded locale");
            for (key, value) in extra {
                locale.entries.entry(key).or_insert(value);
            }
        }
        Ok(set)
    }

    pub fn languages(&self) -> impl Iterator<Item = Language> + '_ {
        self.locales.keys().copied()
    }

    pub fn locale(&self, language: Language) -> Option<&Locale> {
        self.locales.get(&language)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every embedded file loads, and loads as the language its name says.
    #[test]
    fn embedded_loads_all_nine_locales() {
        let set = LocaleSet::embedded().unwrap();
        let languages: Vec<_> = set.languages().collect();
        assert_eq!(
            languages,
            Language::ALL,
            "the embedded set must cover exactly the nine shipped languages"
        );
        // Spot-check that each file's content really is its language: these
        // keys exist in every locale, in its own script.
        for (language, expected) in [
            (Language::En, "Refresh Projects"),
            (Language::Es, "Actualizar proyectos"),
            (Language::De, "Projekte aktualisieren"),
            (Language::Ja, "プロジェクトリストを再読み込み"),
            (Language::Ko, "프로젝트 새로고침"),
            (Language::Fr, "Rafraîchir les projets"),
            (Language::Ru, "Обновить проекты"),
            (Language::ZhHans, "刷新项目"),
            (Language::ZhHant, "刷新專案"),
        ] {
            let locale = set.locale(language).unwrap();
            assert!(!locale.is_empty(), "{} must not be empty", language.code());
            assert_eq!(
                locale.get("projects:tooltip:refresh"),
                Some(expected),
                "{}: projects:tooltip:refresh",
                language.code()
            );
        }
    }

    /// The JSON5 features the locale files actually use parse: comments,
    /// single-quoted strings, trailing commas.
    #[test]
    fn json5_features_parse() {
        let text = "{
            translation: {
                // a comment
                'single:quoted': 'value with \" escapes',
                \"double:quoted\": 'trailing comma below',
            }
        }";
        let locale = Locale::parse(Language::En, text).unwrap();
        assert_eq!(locale.get("single:quoted"), Some("value with \" escapes"));
        assert_eq!(locale.get("double:quoted"), Some("trailing comma below"));
    }

    /// A real shipped file exercises single-quoted keys end to end: fr.json5
    /// quotes most of its keys with `'` (all nine files use trailing commas;
    /// every file except fr uses `//` comments).
    #[test]
    fn fr_file_uses_single_quotes() {
        let set = LocaleSet::embedded().unwrap();
        let fr = set.locale(Language::Fr).unwrap();
        assert_eq!(
            fr.get("projects:tooltip:refresh"),
            Some("Rafraîchir les projets")
        );
    }

    #[test]
    fn duplicate_keys_are_rejected() {
        let text = r#"{ translation: { "a:b": "one", "a:b": "two" } }"#;
        let error = Locale::parse(Language::En, text).unwrap_err();
        // The json5 deserializer appends a position to custom messages.
        assert!(
            matches!(&error, LocaleError { language: Language::En, kind: LocaleErrorKind::Structure, message, .. } if message.contains("duplicate translation key 'a:b'")),
            "got {error:?}"
        );
    }

    #[test]
    fn non_string_values_are_rejected() {
        let text = r#"{ translation: { "a:b": 5 } }"#;
        let error = Locale::parse(Language::En, text).unwrap_err();
        assert!(
            matches!(&error, LocaleError { kind: LocaleErrorKind::Structure, message, .. } if message.contains("must map to a string")),
            "got {error:?}"
        );
    }

    #[test]
    fn missing_translation_namespace_is_rejected() {
        let error = Locale::parse(Language::En, "{}").unwrap_err();
        assert!(
            matches!(&error, LocaleError { kind: LocaleErrorKind::Structure, message, .. } if message.contains("missing top-level")),
            "got {error:?}"
        );
        // The unknown-key path needs `translation` present (the missing
        // check runs first); an extra sibling key trips it.
        let error = Locale::parse(Language::En, r#"{ translation: {}, other: {} }"#).unwrap_err();
        assert!(
            matches!(&error, LocaleError { kind: LocaleErrorKind::Structure, message, .. } if message.contains("unknown top-level key")),
            "got {error:?}"
        );
    }

    #[test]
    fn malformed_json5_is_rejected() {
        let error = Locale::parse(Language::En, "{ translation: ").unwrap_err();
        assert!(
            matches!(
                &error,
                LocaleError {
                    kind: LocaleErrorKind::Json,
                    ..
                }
            ),
            "got {error:?}"
        );
    }

    #[test]
    fn empty_keys_are_rejected() {
        let text = r#"{ translation: { "": "value" } }"#;
        let error = Locale::parse(Language::En, text).unwrap_err();
        assert!(
            matches!(&error, LocaleError { kind: LocaleErrorKind::Structure, message, .. } if message.contains("empty translation key")),
            "got {error:?}"
        );
    }
}
