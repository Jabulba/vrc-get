// SPDX-License-Identifier: MPL-2.0

//! Text specific to the native workspace. Keep the shared upstream catalogs
//! separate so their keys, markup and fallbacks can change independently.

use super::{Language, Values, interpolate, locale::Entries, plural};
use std::collections::BTreeMap;
use std::sync::LazyLock;

type Catalog = BTreeMap<String, String>;

impl Language {
    fn native(self) -> &'static Catalog {
        // Parse each selected language once. GPUI can borrow these labels
        // for the lifetime of a window, even across a language change.
        macro_rules! catalog {
            ($file:literal) => {{
                static CATALOG: LazyLock<Catalog> = LazyLock::new(|| {
                    serde_json::from_str::<Entries>(include_str!(concat!(
                        "native/", $file, ".json"
                    )))
                    .expect(concat!("invalid native catalog for ", $file))
                    .0
                });
                &CATALOG
            }};
        }
        match self {
            Self::En => catalog!("en"),
            Self::Es => catalog!("es"),
            Self::De => catalog!("de"),
            Self::Ja => catalog!("ja"),
            Self::Ko => catalog!("ko"),
            Self::Fr => catalog!("fr"),
            Self::Ru => catalog!("ru"),
            Self::ZhHans => catalog!("zh_hans"),
            Self::ZhHant => catalog!("zh_hant"),
        }
    }

    pub(crate) fn ui(self, key: &'static str) -> &'static str {
        self.native()
            .get(key)
            .or_else(|| Self::En.native().get(key))
            .map_or_else(
                || {
                    log::warn!("Missing native translation for {key}");
                    key
                },
                String::as_str,
            )
    }

    pub(crate) fn message(self, key: &'static str, values: Values) -> String {
        let text = if let Some(n) = values.count_value() {
            let category = plural::category(self, n);
            let catalog = self.native();
            catalog
                .get(&format!("{key}.{category}"))
                .or_else(|| catalog.get(&format!("{key}.other")))
                .or_else(|| {
                    Self::En
                        .native()
                        .get(&format!("{key}.{}", plural::category(Self::En, n)))
                })
                .map_or_else(|| self.ui(key), String::as_str)
        } else {
            self.ui(key)
        };
        interpolate(text, &values).into_owned()
    }

    pub(crate) fn quantity(self, key: &'static str, count: usize) -> String {
        self.message(key, Values::new().count(count as i64))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn placeholders(text: &str) -> Vec<&str> {
        let mut names = Vec::new();
        for part in text.split("{{").skip(1) {
            let (name, _) = part
                .split_once("}}")
                .unwrap_or_else(|| panic!("Unclosed placeholder in {text}"));
            assert!(
                !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'),
                "Invalid placeholder in {text}"
            );
            names.push(name);
        }
        assert_eq!(text.matches(['{', '}']).count(), 4 * names.len(), "{text}");
        names.sort_unstable();
        names
    }

    #[test]
    fn every_native_catalog_has_the_same_messages_and_placeholders() {
        let en = Language::En.native();
        for language in Language::ALL {
            let catalog = language.native();
            let mut expected = en.len();
            for (key, english) in en {
                let mut keys = vec![key.clone()];
                if let Some(stem) = key.strip_suffix(".other") {
                    assert!(en.contains_key(&format!("{stem}.one")), "{key}");
                    if language == Language::Ru {
                        keys.extend([format!("{stem}.few"), format!("{stem}.many")]);
                        expected += 2;
                    }
                }
                for key in keys {
                    let value = catalog
                        .get(&key)
                        .unwrap_or_else(|| panic!("{language:?} is missing {key}"));
                    assert!(!value.trim().is_empty(), "{language:?} has an empty {key}");
                    assert_eq!(
                        placeholders(value),
                        placeholders(english),
                        "{language:?} {key}"
                    );
                }
            }
            assert_eq!(catalog.len(), expected, "Unexpected keys in {language:?}");
        }
    }

    #[test]
    fn workspace_fills_shared_gaps_without_replacing_upstream_translations() {
        use crate::i18n::LocaleSet;
        let original = LocaleSet::embedded().unwrap();
        let workspace = LocaleSet::for_workspace().unwrap();
        let en = original.locale(Language::En).unwrap();
        for language in Language::ALL {
            let shared = original.locale(language).unwrap();
            let locale = workspace.locale(language).unwrap();
            for (key, value) in shared.entries() {
                assert_eq!(locale.get(key), Some(value.as_str()));
            }
            for (key, value) in locale.entries() {
                if shared.get(key).is_some() {
                    continue;
                }
                let reference = key
                    .strip_suffix("_few")
                    .or_else(|| key.strip_suffix("_many"))
                    .map(|stem| format!("{stem}_other"));
                let english = en
                    .get(reference.as_deref().unwrap_or(key))
                    .unwrap_or_else(|| panic!("Missing shared key {key}"));
                assert_eq!(
                    placeholders(value),
                    placeholders(english),
                    "{language:?} {key}"
                );
                assert!(!value.trim().is_empty());
            }
            assert!(locale.get("projects:dialog:libxml2 bundled").is_some());
        }
        assert_eq!(
            workspace.t(
                Language::Ru,
                "general:last modified:hours",
                &Values::new().count(2)
            ),
            "2 часа назад"
        );
        assert_eq!(
            workspace.t(
                Language::Ru,
                "general:last modified:minutes",
                &Values::new().count(12)
            ),
            "12 минут назад"
        );
    }

    #[test]
    fn native_quantities_apply_each_languages_plural_rules() {
        for (lang, count, form) in [
            (Language::En, 0, "other"),
            (Language::Fr, 0, "one"),
            (Language::Fr, 1_000_000, "other"),
            (Language::Ja, 1, "other"),
            (Language::Ru, 1, "one"),
            (Language::Ru, 2, "few"),
            (Language::Ru, 5, "many"),
            (Language::Ru, 11, "many"),
            (Language::Ru, 21, "one"),
            (Language::Ru, 22, "few"),
            (Language::Ru, 25, "many"),
        ] {
            let expected = &lang.native()[&format!("packages.count.{form}")];
            assert_eq!(
                lang.quantity("packages.count", count),
                expected.replace("{{count}}", &count.to_string())
            );
        }
    }

    #[test]
    fn project_names_are_interpolated_once_as_plain_text() {
        let name = "<b>{{name}}</b> & {{folder}}";
        for lang in Language::ALL {
            let label = lang.message(
                "library.favorite",
                Values::new().var("name", name).var("folder", "path"),
            );
            assert!(label.contains(name), "{lang:?} {label}");
        }
    }
}
