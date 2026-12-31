// SPDX-License-Identifier: MPL-2.0

//! Text specific to the native workspace. Keep the shared upstream catalogs
//! separate so their keys, markup and fallbacks can change independently.

use super::{Language, Values, interpolate, plural};
use std::collections::BTreeMap;
use std::sync::LazyLock;

type Catalog = BTreeMap<String, String>;

impl Language {
    fn native(self) -> &'static Catalog {
        // Parse each selected language once. GPUI can borrow these labels
        // for the lifetime of a window, even across a language change.
        static EN: LazyLock<Catalog> = LazyLock::new(|| {
            serde_json::from_str(include_str!("native/en.json"))
                .expect("invalid native English catalog")
        });
        &EN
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
