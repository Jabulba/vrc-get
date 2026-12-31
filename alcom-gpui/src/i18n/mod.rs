/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! Localization for the native ALCOM app (ticket #011).
//!
//! The native workspace keeps its own messages in `i18n/native/`. Shared
//! messages still use the shipping web UI's i18next setup (verified against
//! `vrc-get-gui/lib/i18n.ts` and the i18next 26.5.5 source in its
//! `node_modules`):
//!
//! - **Source of truth**: the nine JSON5 files under `vrc-get-gui/locales/`
//!   are embedded byte-identically ([`Locale::parse`] docs in [`locale`]) and
//!   reused unchanged. GPUI-specific messages live under `i18n/native/`.
//! - **Lookup**: the fallback chain is `[current, en]` (deduplicated,
//!   `fallbackLng: "en"`). Per language, i18next builds
//!   `[key, key_<plural>, key_zero?]` and *pops* it — so the tried order is
//!   zero (only when `count == 0`), plural (only when a numeric `count` is
//!   passed), then the bare key. A miss falls to the next language; a miss in
//!   every language returns the **key itself** (plus a warn, like i18next's
//!   `missingKey` log).
//! - **Plurals**: CLDR cardinal categories per [`plural`], ground-truthed
//!   against the engine the old UI runs on (`Intl.PluralRules`).
//! - **Interpolation**: `{{var}}` with the regex `{{(.+?)}}` semantics — at
//!   least one inner character, no newline inside, first `}}` closes, the
//!   name is trimmed, lookup is exact, an undefined variable is left
//!   as-is (`skipOnVariables`), defined non-string values render like JS
//!   `String(v)`. `escapeValue: false` — values are inserted raw.
//! - **Rich text**: `<Trans>`-style strings go through [`LocaleSet::translate_rich`]:
//!   interpolate the whole string, parse the tag markup leniently, then
//!   interpolate the text nodes again. Tags never reach the screen as markup.
//!
//! Keys keep their `namespace:sub:key` shape because the old UI sets
//! `nsSeparator: "::"` — a single colon never splits a key — and the stores
//! are flat, so lookup is an exact string match.

pub mod gate;

mod locale;
mod native;
mod plural;
mod render;
mod rich_text;

pub use locale::{Locale, LocaleError, LocaleErrorKind, LocaleSet};
pub use render::RichStyle;
pub use rich_text::{InlineTag, RichNode, RichText, parse as parse_rich_text};

use std::borrow::Cow;
use std::collections::BTreeMap;

/// The nine languages ALCOM ships.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum Language {
    #[default]
    En,
    Es,
    De,
    Ja,
    Ko,
    Fr,
    Ru,
    ZhHans,
    ZhHant,
}

impl Language {
    /// Cycle order — exactly the old UI's `languages` array
    /// (`Object.keys(languageResources)` in `lib/i18n.ts`), which the dev
    /// switcher (Ctrl+L / Cmd+L, Shift reverses) cycles through.
    pub const ALL: [Language; 9] = [
        Language::En,
        Language::Es,
        Language::De,
        Language::Ja,
        Language::Ko,
        Language::Fr,
        Language::Ru,
        Language::ZhHans,
        Language::ZhHant,
    ];

    /// The locale file code; also what `GuiConfig.language` stores.
    pub const fn code(self) -> &'static str {
        match self {
            Language::En => "en",
            Language::Es => "es",
            Language::De => "de",
            Language::Ja => "ja",
            Language::Ko => "ko",
            Language::Fr => "fr",
            Language::Ru => "ru",
            Language::ZhHans => "zh_hans",
            Language::ZhHant => "zh_hant",
        }
    }

    /// Exact code match (`"zh_hans"` etc.), derived from [`Language::ALL`]
    /// and [`Language::code`] — the single enumeration of the nine languages.
    pub fn parse(code: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|language| language.code() == code)
    }

    /// Old-UI parity for unknown codes: i18next's fallback chain ends up
    /// serving `en` values, so an unrecognized code resolves to English.
    pub fn language_for_code(code: &str) -> Self {
        Self::parse(code).unwrap_or(Self::En)
    }

    /// The dev-switcher cycle (old UI `languageAt(delta)`): positive delta
    /// moves forward, negative moves backward, wrapping in both directions.
    pub fn next(self, delta: i32) -> Self {
        let index = Self::ALL
            .iter()
            .position(|language| *language == self)
            .expect("ALL covers every variant");
        let length = Self::ALL.len() as i32;
        Self::ALL[((index as i32 + delta).rem_euclid(length)) as usize]
    }
}

impl<'de> serde::Deserialize<'de> for Language {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        use serde::de::{Error, Visitor};

        struct LanguageVisitor;

        impl<'de> Visitor<'de> for LanguageVisitor {
            type Value = Language;

            fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
                formatter.write_str(
                    "a language code: \"en\", \"es\", \"de\", \"ja\", \"ko\", \"fr\", \"ru\", \
                     \"zh_hans\", or \"zh_hant\"",
                )
            }

            fn visit_str<E: Error>(self, code: &str) -> Result<Self::Value, E> {
                Language::parse(code)
                    .ok_or_else(|| E::custom(format!("unknown language code {code:?}")))
            }
        }

        deserializer.deserialize_str(LanguageVisitor)
    }
}

/// One interpolation value: text, or a number rendered like JS `String(v)`.
///
/// Rust's `Display` for `f64` matches JS number formatting for every value
/// ALCOM interpolates (counts, sizes); the two diverge only above 1e21
/// (residual risk tracked in the ticket).
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Text(String),
    Number(f64),
}

impl Value {
    fn to_display(&self) -> Cow<'_, str> {
        match self {
            Value::Text(text) => Cow::Borrowed(text),
            Value::Number(number) => Cow::Owned(format!("{number}")),
        }
    }
}

impl From<&str> for Value {
    fn from(text: &str) -> Self {
        Value::Text(text.to_string())
    }
}

impl From<String> for Value {
    fn from(text: String) -> Self {
        Value::Text(text)
    }
}

impl From<f64> for Value {
    fn from(number: f64) -> Self {
        Value::Number(number)
    }
}

impl From<i32> for Value {
    fn from(number: i32) -> Self {
        Value::Number(number as f64)
    }
}

impl From<i64> for Value {
    fn from(number: i64) -> Self {
        Value::Number(number as f64)
    }
}

/// The values a translation call may interpolate (`{{msg}}`, `{{count}}`, ...).
///
/// A numeric `count` additionally enables plural resolution; i18next ignores
/// a `count` that is a string, and so does [`Values::count_value`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Values(BTreeMap<String, Value>);

impl Values {
    pub fn new() -> Self {
        Self::default()
    }

    /// Builder-style insert, e.g. `Values::new().var("msg", err.as_str())`.
    pub fn var(mut self, name: &str, value: impl Into<Value>) -> Self {
        self.0.insert(name.to_string(), value.into());
        self
    }

    /// The i18next `count` option: a number, which enables plural handling.
    pub fn count(self, count: i64) -> Self {
        self.var("count", count)
    }

    pub fn insert(&mut self, name: &str, value: impl Into<Value>) {
        self.0.insert(name.to_string(), value.into());
    }

    pub fn get(&self, name: &str) -> Option<&Value> {
        self.0.get(name)
    }

    /// i18next's `needsPluralHandling`: `count` must be defined and not a
    /// string. A `count` stored as text simply never triggers plurals.
    pub(crate) fn count_value(&self) -> Option<i64> {
        match self.0.get("count") {
            Some(Value::Number(number)) => Some(*number as i64),
            _ => None,
        }
    }
}

impl LocaleSet {
    /// i18next's `t()`: resolve with the fallback chain and plural handling,
    /// then interpolate. On a miss, returns the key itself (i18next parity)
    /// and warns.
    pub fn t<'a>(&'a self, language: Language, key: &'a str, values: &Values) -> Cow<'a, str> {
        match self.lookup(language, key, values) {
            Some(found) => interpolate(found, values),
            None => {
                log::warn!("missing translation {key:?} for {}", language.code());
                Cow::Borrowed(key)
            }
        }
    }

    /// The `<Trans>`-flavored variant: resolve, interpolate the whole
    /// string, parse the inline markup, and interpolate the text nodes
    /// again (values cannot create markup — see [`rich_text`]).
    pub fn translate_rich(&self, language: Language, key: &str, values: &Values) -> RichText {
        let found = match self.lookup(language, key, values) {
            Some(found) => found,
            None => {
                log::warn!("missing translation {key:?} for {}", language.code());
                key
            }
        };
        let interpolated = interpolate(found, values);
        rich_text::parse(&interpolated).interpolate_text_nodes(values)
    }

    /// The language selectors' option labels: the nine languages' native
    /// names in [`Language::ALL`] order. Each option is looked up in its
    /// own locale — the old UI's `tc("settings:langName", { lng: lang })`
    /// per-call language override (`components/common-setting-parts.tsx`) —
    /// so every option renders in its own language, whatever the current
    /// UI language is.
    pub fn language_option_labels(&self) -> impl Iterator<Item = Cow<'_, str>> + '_ {
        Language::ALL
            .iter()
            .map(move |&lang| self.t(lang, "settings:langName", &Values::new()))
    }

    /// i18next's `resolve()`: the `[current, en]` chain (deduplicated), and
    /// per language the key candidates in the order i18next pops them —
    /// `key_zero` (only for `count == 0`), `key_<category>`, then `key`.
    fn lookup(&self, language: Language, key: &str, values: &Values) -> Option<&str> {
        let fallback = (language != Language::En).then_some(Language::En);
        for code_language in [Some(language), fallback].into_iter().flatten() {
            let Some(locale) = self.locale(code_language) else {
                continue;
            };
            if let Some(count) = values.count_value() {
                if count == 0
                    && let Some(value) = locale.get(&format!("{key}_zero"))
                {
                    return Some(value);
                }
                let category = plural::category(code_language, count);
                if let Some(value) = locale.get(&format!("{key}_{category}")) {
                    return Some(value);
                }
            }
            if let Some(value) = locale.get(key) {
                return Some(value);
            }
        }
        None
    }
}

/// Interpolates `{{var}}` placeholders with [`Values`], mirroring i18next's
/// interpolator: the regex `{{(.+?)}}` (global, lazy) over the string — at
/// least one inner character, no newline inside, the first `}}` closes —
/// then an exact, trimmed name lookup. Undefined variables are left exactly
/// as written (`skipOnVariables`); a failed regex match at a `{{` retries one
/// character later, which for this pattern is indistinguishable from leaving
/// the region literal.
pub(crate) fn interpolate<'a>(raw: &'a str, values: &Values) -> Cow<'a, str> {
    if !raw.contains("{{") {
        return Cow::Borrowed(raw);
    }
    let chars: Vec<char> = raw.chars().collect();
    let mut out = String::with_capacity(raw.len());
    let mut index = 0;
    let mut changed = false;
    while index < chars.len() {
        if chars[index] == '{'
            && chars.get(index + 1) == Some(&'{')
            && let Some((inner, end)) = match_placeholder(&chars, index)
        {
            let name: String = inner.iter().collect();
            match values.get(name.trim()) {
                Some(value) => {
                    out.push_str(&value.to_display());
                    changed = true;
                }
                None => {
                    // Undefined: leave the placeholder as-is.
                    out.push_str("{{");
                    out.extend(inner.iter());
                    out.push_str("}}");
                }
            }
            index = end;
            continue;
        }
        // Nothing matched at this position: JS retries one character later.
        out.push(chars[index]);
        index += 1;
    }
    if changed {
        Cow::Owned(out)
    } else {
        Cow::Borrowed(raw)
    }
}

/// Mirrors the regex `{{(.+?)}}` anchored at `start` (which must be `{{`):
/// returns the inner characters and the index after the closing `}}`.
/// `None` when no match is possible at `start` — a newline inside the inner,
/// or no closing `}}` at all.
fn match_placeholder(chars: &[char], start: usize) -> Option<(&[char], usize)> {
    let inner_start = start + 2;
    let mut index = inner_start;
    while index + 1 < chars.len() {
        if chars[index] == '}' && chars[index + 1] == '}' {
            if index == inner_start {
                // Empty inner: the regex needs one character — keep scanning;
                // a later `}}` yields a non-empty inner.
            } else if chars[inner_start..index].contains(&'\n') {
                // Newline inside: the regex can never match here.
                return None;
            } else {
                return Some((&chars[inner_start..index], index + 2));
            }
        }
        index += 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_all_matches_old_ui_cycle_order() {
        let codes: Vec<&str> = Language::ALL.iter().map(|lang| lang.code()).collect();
        assert_eq!(
            codes,
            [
                "en", "es", "de", "ja", "ko", "fr", "ru", "zh_hans", "zh_hant"
            ]
        );
    }

    #[test]
    fn next_cycles_in_both_directions_with_wraparound() {
        assert_eq!(Language::En.next(1), Language::Es);
        assert_eq!(Language::Es.next(-1), Language::En);
        // Wraps backwards from the first and forwards from the last.
        assert_eq!(Language::En.next(-1), Language::ZhHant);
        assert_eq!(Language::ZhHant.next(1), Language::En);
        // Full-circle deltas are identity; larger ones keep cycling.
        assert_eq!(Language::En.next(9), Language::En);
        assert_eq!(Language::En.next(10), Language::Es);
        assert_eq!(Language::Es.next(10), Language::De);
    }

    #[test]
    fn parse_round_trips_every_code() {
        for language in Language::ALL {
            assert_eq!(Language::parse(language.code()), Some(language));
        }
        assert_eq!(Language::parse("zh-Hans"), None);
        assert_eq!(Language::parse("english"), None);
        // Unknown codes fall back to English, like i18next's chain does.
        assert_eq!(Language::language_for_code("zh_hant"), Language::ZhHant);
        assert_eq!(Language::language_for_code("xx"), Language::En);
    }

    #[test]
    fn embedded_set_covers_nine_languages() {
        let set = LocaleSet::embedded().unwrap();
        assert_eq!(set.languages().count(), 9);
        for language in Language::ALL {
            let locale = set.locale(language).expect("every language embedded");
            assert!(!locale.is_empty(), "{} is empty", language.code());
        }
    }

    #[test]
    fn language_option_labels_render_each_option_in_its_own_language() {
        let set = LocaleSet::embedded().unwrap();
        // The setup and settings language selectors build their options
        // from this mapping — the old UI's `tc("settings:langName",
        // { lng: lang })` per-call language override — so every option
        // shows its native name, whatever the current UI language is.
        let labels: Vec<String> = set
            .language_option_labels()
            .map(|label| label.into_owned())
            .collect();
        assert_eq!(
            labels,
            [
                "English",
                "Español",
                "Deutsch",
                "日本語",
                "한국어",
                "Français",
                "Русский",
                "简体中文",
                "繁體中文",
            ]
        );
    }

    #[test]
    fn missing_key_returns_the_key_itself() {
        let set = LocaleSet::embedded().unwrap();
        assert_eq!(
            set.t(Language::Es, "no:such:key", &Values::new()),
            "no:such:key"
        );
        // The rich path degrades the same way.
        assert_eq!(
            set.translate_rich(Language::Es, "no:such:key", &Values::new())
                .to_plain_text(),
            "no:such:key"
        );
    }

    #[test]
    fn es_missing_keys_fall_back_to_english() {
        let set = LocaleSet::embedded().unwrap();
        // `general:button:copy` is absent from es.json5 (tracked in
        // known_drift) — i18next's `en` fallback serves the English value.
        assert_eq!(
            set.t(Language::Es, "general:button:copy", &Values::new()),
            "Copy"
        );
    }

    #[test]
    fn plurals_resolve_per_language_category() {
        let set = LocaleSet::embedded().unwrap();
        let days = "general:last modified:days";
        // de: one at 1 ("Gestern" has no placeholder), otherwise other.
        assert_eq!(
            set.t(Language::De, days, &Values::new().count(1)),
            "Gestern"
        );
        assert_eq!(
            set.t(Language::De, days, &Values::new().count(3)),
            "Vor 3 Tagen"
        );
        // ru: one/few/many. 2 is "few", which ru.json5 does not have —
        // neither does the base key — so the English fallback serves it.
        assert_eq!(
            set.t(Language::Ru, days, &Values::new().count(1)),
            "1 день назад"
        );
        assert_eq!(
            set.t(Language::Ru, days, &Values::new().count(2)),
            "2 days ago"
        );
        assert_eq!(
            set.t(Language::Ru, days, &Values::new().count(5)),
            "5 days ago"
        );
        // fr: "one" covers 0 and 1.
        assert_eq!(
            set.t(Language::Fr, days, &Values::new().count(0)),
            "Il y a 0 jour"
        );
        // en: one vs other.
        let packages = "projects:manage:n packages selected";
        assert_eq!(
            set.t(Language::En, packages, &Values::new().count(1)),
            "1 package selected"
        );
        assert_eq!(
            set.t(Language::En, packages, &Values::new().count(5)),
            "5 packages selected"
        );
    }

    #[test]
    fn string_count_never_triggers_plurals() {
        let set = LocaleSet::embedded().unwrap();
        // i18next: `needsPluralHandling` requires a non-string count. The
        // days family has no bare key, so the key itself comes back.
        assert_eq!(
            set.t(
                Language::De,
                "general:last modified:days",
                &Values::new().var("count", "3")
            ),
            "general:last modified:days"
        );
    }

    #[test]
    fn interpolation_fills_defined_and_skips_undefined() {
        assert_eq!(
            interpolate(
                "Error loading projects: {{msg}}",
                &Values::new().var("msg", "boom")
            ),
            "Error loading projects: boom"
        );
        assert_eq!(
            interpolate("at {{path}} now", &Values::new()),
            "at {{path}} now"
        );
        // Names are trimmed before lookup.
        assert_eq!(
            interpolate("{{ msg }}", &Values::new().var("msg", "x")),
            "x"
        );
        // An empty value fills with the empty string.
        assert_eq!(
            interpolate("a{{msg}}b", &Values::new().var("msg", "")),
            "ab"
        );
    }

    #[test]
    fn interpolation_mirrors_the_regex_edge_cases() {
        // Empty inner: the regex needs one character — literal.
        assert_eq!(interpolate("{{}}", &Values::new().var("", "x")), "{{}}");
        // A newline inside means no match — literal.
        assert_eq!(interpolate("{{a\nb}}", &Values::new()), "{{a\nb}}");
        // A failed match retries one character later: `{{{x}}` matches with
        // inner `{x`, which is undefined — left as-is, verbatim.
        assert_eq!(interpolate("{{{x}}", &Values::new()), "{{{x}}");
        // Interpolation never touches markup around the placeholder.
        assert_eq!(
            interpolate(
                "<path>{{path}}</path>",
                &Values::new().var("path", "/tmp/x")
            ),
            "<path>/tmp/x</path>"
        );
    }

    #[test]
    fn numbers_render_like_js_string() {
        assert_eq!(interpolate("{{n}}", &Values::new().var("n", 5.0_f64)), "5");
        assert_eq!(
            interpolate("{{n}}", &Values::new().var("n", 5.5_f64)),
            "5.5"
        );
        assert_eq!(interpolate("{{n}}", &Values::new().var("n", -7_i32)), "-7");
        assert_eq!(interpolate("{{n}}", &Values::new().var("n", 9_i64)), "9");
        // count interpolates like any other value.
        assert_eq!(
            interpolate("{{count}} left", &Values::new().count(2)),
            "2 left"
        );
    }

    #[test]
    fn translate_rich_builds_the_expected_tree() {
        let set = LocaleSet::embedded().unwrap();
        let rich = set.translate_rich(
            Language::En,
            "projects:hint:path of creating project",
            &Values::new().var("path", "/tmp/new project"),
        );
        assert_eq!(
            rich.nodes(),
            &[
                RichNode::Text("The new project will be at ".into()),
                RichNode::Element {
                    tag: InlineTag::Path,
                    children: vec![RichNode::Text("/tmp/new project".into())],
                },
                RichNode::Text(".".into()),
            ]
        );
        assert_eq!(
            rich.to_plain_text(),
            "The new project will be at /tmp/new project."
        );
    }

    #[test]
    fn translate_rich_parses_breaks_and_links() {
        let set = LocaleSet::embedded().unwrap();
        let rich = set.translate_rich(Language::En, "setup:finish:description", &Values::new());
        // "You have successfully completed the setup process!" + break + ...
        assert!(rich.to_plain_text().contains('\n'));
        assert!(!rich.to_plain_text().contains("<br"));

        let linked = set.translate_rich(
            Language::En,
            "projects:manage:dialog:missing dependencies description",
            &Values::new(),
        );
        assert!(linked.nodes().iter().any(|node| matches!(
            node,
            RichNode::Element {
                tag: InlineTag::ExternalLink { href },
                ..
            } if href == "https://vpm-catalog.vercel.app/"
        )));
    }

    #[test]
    fn rich_error_message_interpolates_msg() {
        let set = LocaleSet::embedded().unwrap();
        let rich = set.translate_rich(
            Language::En,
            "projects:error:load error",
            &Values::new().var("msg", "disk on fire"),
        );
        assert_eq!(rich.to_plain_text(), "Error loading projects: disk on fire");
    }

    /// Audit guard for the #021 carry (latent `t()`-on-`<Trans>` misuse): the
    /// keys resolved through the **plain** `t()` path in `projects/dialogs.rs`
    /// and the updater module must not carry rich-text markup in any locale —
    /// the plain path would render that markup raw to the screen. This pushes
    /// each audited key through **both** conversion paths across the full
    /// language matrix: for a markup-free key `t()` (raw string) and
    /// `translate_rich().to_plain_text()` (tags stripped) agree; if markup
    /// ever creeps into one of these keys the two paths diverge and this test
    /// fails, naming the key and the locale.
    #[test]
    fn plain_rendered_audited_keys_agree_across_the_locale_matrix() {
        // Keys the plain `t()` path resolves in dialogs.rs (buttons, dialog
        // titles, name-check / validation hints) and the updater module (dialog
        // labels, toasts). Audited markup-free across all nine locales.
        const PLAIN_KEYS: &[&str] = &[
            "general:button:add",
            "general:button:cancel",
            "general:button:check installation",
            "general:button:close",
            "general:button:continue",
            "general:button:reset",
            "general:button:save",
            "general:button:select",
            "general:name",
            "projects:button:create",
            "projects:button:remove from list",
            "projects:button:remove directory",
            "projects:button:retry remove directory",
            "projects:create new project",
            "projects:dialog:backup header",
            "projects:dialog:command-line arguments",
            "projects:dialog:copy project",
            "projects:dialog:customize command line arguments",
            "projects:dialog:keep using this version",
            "projects:dialog:launch options",
            "projects:dialog:libxml2 required",
            "projects:dialog:missing unitypackages",
            "projects:dialog:open unity hub",
            "projects:dialog:rosetta required",
            "projects:dialog:select unity header",
            "projects:dialog:unity not found",
            "projects:dialog:unity not found but china found",
            "projects:dialog:unity not found but international found",
            "projects:dialog:use china version",
            "projects:dialog:use default command line arguments",
            "projects:dialog:use international version",
            "projects:empty command line arguments",
            "projects:hint:create project ready",
            "projects:hint:invalid project name",
            "projects:hint:project already exists",
            "projects:hint:some arguments are empty",
            "projects:hint:warn multibyte char in project name",
            "projects:hint:warn symbol in project name",
            "projects:remove project",
            "projects:set project display name",
            "check update:dialog:changelog",
            "check update:dialog:current version",
            "check update:dialog:dismiss",
            "check update:dialog:downloading...",
            "check update:dialog:latest version",
            "check update:dialog:new version updater how to upgrade fallback",
            "check update:dialog:open download page",
            "check update:dialog:relaunching...",
            "check update:dialog:title",
            "check update:dialog:update",
            "check update:toast:no updates",
        ];
        let set = LocaleSet::embedded().unwrap();
        let values = Values::new();
        for key in PLAIN_KEYS {
            for language in Language::ALL {
                let plain = set.t(language, key, &values).into_owned();
                let rich = set.translate_rich(language, key, &values).to_plain_text();
                assert_eq!(
                    plain,
                    rich,
                    "key {key:?} in {}: plain t() path and rich <Trans> path diverge; t() would leak raw markup",
                    language.code()
                );
            }
        }
    }
}
