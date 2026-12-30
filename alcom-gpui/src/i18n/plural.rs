/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! CLDR plural-category selection for the nine ALCOM languages.
//!
//! The old UI resolves plural suffixes with the JavaScript engine's ICU
//! (`Intl.PluralRules`, via i18next's `PluralResolver.getSuffix`). The table
//! below is the ground truth those engines produce for every language and
//! count the locale files can ask about; [`category`] must agree with it
//! exactly, which the tests in this module verify over 0..=200 plus the
//! CLDR-relevant special values (millions, billions, teens, ...).

use crate::i18n::Language;

/// The plural category of `count` in `language`, as `Intl.PluralRules` would
/// classify it (cardinal, the only type i18next uses here).
pub(crate) fn category(language: Language, count: i64) -> &'static str {
    match language {
        // en, de: one at exactly 1, everything else "other".
        Language::En | Language::De => {
            if count == 1 {
                "one"
            } else {
                "other"
            }
        }
        // es: one at 1; "many" for exact millions (n != 0 && n % 1_000_000 == 0).
        Language::Es => {
            if count == 1 {
                "one"
            } else if count != 0 && count % 1_000_000 == 0 {
                "many"
            } else {
                "other"
            }
        }
        // fr: one covers 0 AND 1; "many" for exact millions.
        Language::Fr => {
            if count == 0 || count == 1 {
                "one"
            } else if count != 0 && count % 1_000_000 == 0 {
                "many"
            } else {
                "other"
            }
        }
        // ja, ko, zh_*: a single category.
        Language::Ja | Language::Ko | Language::ZhHans | Language::ZhHant => "other",
        // ru: the classic Slavonic three-way split.
        Language::Ru => {
            let mod10 = count.rem_euclid(10);
            let mod100 = count.rem_euclid(100);
            if mod10 == 1 && mod100 != 11 {
                "one"
            } else if (2..=4).contains(&mod10) && !(12..=14).contains(&mod100) {
                "few"
            } else if mod10 == 0 || (5..=9).contains(&mod10) || (11..=14).contains(&mod100) {
                "many"
            } else {
                "other"
            }
        }
    }
}

/// ICU ground truth: `(language code, category, inclusive count range)`.
/// Generated from Node's `Intl.PluralRules` (the same ICU data the old UI's
/// i18next uses) over 0..=200 plus CLDR-relevant specials, 2026-12-15.
// Test-only ground truth: the non-test lib build must not carry it.
#[cfg(test)]
const PLURAL_TRUTH: &[(&str, &str, i64, i64)] = &[
    ("en", "other", 0, 0),
    ("en", "one", 1, 1),
    ("en", "other", 2, 200),
    ("en", "other", 1000, 1000),
    ("en", "other", 1011, 1014),
    ("en", "other", 1111, 1112),
    ("en", "other", 10000, 10000),
    ("en", "other", 100000, 100000),
    ("en", "other", 999999, 1000002),
    ("en", "other", 1000100, 1000100),
    ("en", "other", 2000000, 2000000),
    ("en", "other", 101000000, 101000000),
    ("en", "other", 1000000000, 1000000000),
    ("en", "other", 1000000000000, 1000000000000),
    ("de", "other", 0, 0),
    ("de", "one", 1, 1),
    ("de", "other", 2, 200),
    ("de", "other", 1000, 1000),
    ("de", "other", 1011, 1014),
    ("de", "other", 1111, 1112),
    ("de", "other", 10000, 10000),
    ("de", "other", 100000, 100000),
    ("de", "other", 999999, 1000002),
    ("de", "other", 1000100, 1000100),
    ("de", "other", 2000000, 2000000),
    ("de", "other", 101000000, 101000000),
    ("de", "other", 1000000000, 1000000000),
    ("de", "other", 1000000000000, 1000000000000),
    ("es", "other", 0, 0),
    ("es", "one", 1, 1),
    ("es", "other", 2, 200),
    ("es", "other", 1000, 1000),
    ("es", "other", 1011, 1014),
    ("es", "other", 1111, 1112),
    ("es", "other", 10000, 10000),
    ("es", "other", 100000, 100000),
    ("es", "other", 999999, 999999),
    ("es", "many", 1000000, 1000000),
    ("es", "other", 1000001, 1000002),
    ("es", "other", 1000100, 1000100),
    ("es", "many", 2000000, 2000000),
    ("es", "many", 101000000, 101000000),
    ("es", "many", 1000000000, 1000000000),
    ("es", "many", 1000000000000, 1000000000000),
    ("fr", "one", 0, 1),
    ("fr", "other", 2, 200),
    ("fr", "other", 1000, 1000),
    ("fr", "other", 1011, 1014),
    ("fr", "other", 1111, 1112),
    ("fr", "other", 10000, 10000),
    ("fr", "other", 100000, 100000),
    ("fr", "other", 999999, 999999),
    ("fr", "many", 1000000, 1000000),
    ("fr", "other", 1000001, 1000002),
    ("fr", "other", 1000100, 1000100),
    ("fr", "many", 2000000, 2000000),
    ("fr", "many", 101000000, 101000000),
    ("fr", "many", 1000000000, 1000000000),
    ("fr", "many", 1000000000000, 1000000000000),
    ("ja", "other", 0, 200),
    ("ja", "other", 1000, 1000),
    ("ja", "other", 1011, 1014),
    ("ja", "other", 1111, 1112),
    ("ja", "other", 10000, 10000),
    ("ja", "other", 100000, 100000),
    ("ja", "other", 999999, 1000002),
    ("ja", "other", 1000100, 1000100),
    ("ja", "other", 2000000, 2000000),
    ("ja", "other", 101000000, 101000000),
    ("ja", "other", 1000000000, 1000000000),
    ("ja", "other", 1000000000000, 1000000000000),
    ("ko", "other", 0, 200),
    ("ko", "other", 1000, 1000),
    ("ko", "other", 1011, 1014),
    ("ko", "other", 1111, 1112),
    ("ko", "other", 10000, 10000),
    ("ko", "other", 100000, 100000),
    ("ko", "other", 999999, 1000002),
    ("ko", "other", 1000100, 1000100),
    ("ko", "other", 2000000, 2000000),
    ("ko", "other", 101000000, 101000000),
    ("ko", "other", 1000000000, 1000000000),
    ("ko", "other", 1000000000000, 1000000000000),
    ("ru", "many", 0, 0),
    ("ru", "one", 1, 1),
    ("ru", "few", 2, 4),
    ("ru", "many", 5, 20),
    ("ru", "one", 21, 21),
    ("ru", "few", 22, 24),
    ("ru", "many", 25, 30),
    ("ru", "one", 31, 31),
    ("ru", "few", 32, 34),
    ("ru", "many", 35, 40),
    ("ru", "one", 41, 41),
    ("ru", "few", 42, 44),
    ("ru", "many", 45, 50),
    ("ru", "one", 51, 51),
    ("ru", "few", 52, 54),
    ("ru", "many", 55, 60),
    ("ru", "one", 61, 61),
    ("ru", "few", 62, 64),
    ("ru", "many", 65, 70),
    ("ru", "one", 71, 71),
    ("ru", "few", 72, 74),
    ("ru", "many", 75, 80),
    ("ru", "one", 81, 81),
    ("ru", "few", 82, 84),
    ("ru", "many", 85, 90),
    ("ru", "one", 91, 91),
    ("ru", "few", 92, 94),
    ("ru", "many", 95, 100),
    ("ru", "one", 101, 101),
    ("ru", "few", 102, 104),
    ("ru", "many", 105, 120),
    ("ru", "one", 121, 121),
    ("ru", "few", 122, 124),
    ("ru", "many", 125, 130),
    ("ru", "one", 131, 131),
    ("ru", "few", 132, 134),
    ("ru", "many", 135, 140),
    ("ru", "one", 141, 141),
    ("ru", "few", 142, 144),
    ("ru", "many", 145, 150),
    ("ru", "one", 151, 151),
    ("ru", "few", 152, 154),
    ("ru", "many", 155, 160),
    ("ru", "one", 161, 161),
    ("ru", "few", 162, 164),
    ("ru", "many", 165, 170),
    ("ru", "one", 171, 171),
    ("ru", "few", 172, 174),
    ("ru", "many", 175, 180),
    ("ru", "one", 181, 181),
    ("ru", "few", 182, 184),
    ("ru", "many", 185, 190),
    ("ru", "one", 191, 191),
    ("ru", "few", 192, 194),
    ("ru", "many", 195, 200),
    ("ru", "many", 1000, 1000),
    ("ru", "many", 1011, 1014),
    ("ru", "many", 1111, 1112),
    ("ru", "many", 10000, 10000),
    ("ru", "many", 100000, 100000),
    ("ru", "many", 999999, 1000000),
    ("ru", "one", 1000001, 1000001),
    ("ru", "few", 1000002, 1000002),
    ("ru", "many", 1000100, 1000100),
    ("ru", "many", 2000000, 2000000),
    ("ru", "many", 101000000, 101000000),
    ("ru", "many", 1000000000, 1000000000),
    ("ru", "many", 1000000000000, 1000000000000),
    ("zh", "other", 0, 200),
    ("zh", "other", 1000, 1000),
    ("zh", "other", 1011, 1014),
    ("zh", "other", 1111, 1112),
    ("zh", "other", 10000, 10000),
    ("zh", "other", 100000, 100000),
    ("zh", "other", 999999, 1000002),
    ("zh", "other", 1000100, 1000100),
    ("zh", "other", 2000000, 2000000),
    ("zh", "other", 101000000, 101000000),
    ("zh", "other", 1000000000, 1000000000),
    ("zh", "other", 1000000000000, 1000000000000),
];

#[cfg(test)]
mod tests {
    use super::*;

    /// The ICU engine Node uses, keyed the way [`PLURAL_TRUTH`] records it.
    fn truth_code(language: Language) -> &'static str {
        // i18next cleans the code before building PluralRules: `zh_hans` is
        // asked for as `zh-hans`, which resolves to the same rules as `zh`.
        match language {
            Language::ZhHans | Language::ZhHant => "zh",
            other => other.code(),
        }
    }

    /// Every language × every count in the ground-truth table agrees with
    /// [`category`], and every count 0..=200 plus the CLDR specials is covered.
    #[test]
    fn category_matches_icu_ground_truth() {
        let mut counts: Vec<i64> = (0..=200).collect();
        counts.extend([
            1000,
            10_000,
            100_000,
            1_000_000,
            1_000_001,
            1_000_100,
            2_000_000,
            101_000_000,
            999_999,
            1_000_002,
            1_000_000_000,
            1_000_000_000_000,
            1011,
            1012,
            1013,
            1014,
            1111,
            1112,
        ]);
        counts.sort_unstable();
        counts.dedup();

        for &count in &counts {
            for language in Language::ALL {
                let code = truth_code(language);
                let expected = PLURAL_TRUTH
                    .iter()
                    .find(|(c, _, start, end)| *c == code && *start <= count && count <= *end)
                    .map(|(_, category, _, _)| *category)
                    .unwrap_or_else(|| panic!("no ground-truth range covers {code} n={count}"));
                assert_eq!(
                    category(language, count),
                    expected,
                    "{} n={count}",
                    language.code()
                );
            }
        }
    }

    /// The table itself covers every language and every count we test.
    #[test]
    fn truth_table_covers_all_languages_and_counts() {
        for language in Language::ALL {
            let code = truth_code(language);
            for count in [0, 1, 2, 5, 11, 21, 100, 1000000] {
                assert!(
                    PLURAL_TRUTH
                        .iter()
                        .any(|(c, _, start, end)| *c == code && *start <= count && count <= *end),
                    "{code} n={count} uncovered"
                );
            }
        }
    }
}
