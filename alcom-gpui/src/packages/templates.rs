/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL-2.0.
 */

//! The templates tab's behaviour contracts, ported from
//! `vrc-get-gui/app/_main/packages/templates/index.tsx` and
//! `vrc-get-gui/lib/project-template.ts` + `lib/import-templates.tsx`: the
//! category/display-id/name resolution, the category-and-favorite ordering,
//! the favorite toggle's list algebra, the per-category row actions, and
//! the template import's duplicate-override flow.

pub(crate) mod catalog;
pub(crate) mod editor;

use alcom_core::operations::projects::TauriProjectTemplateInfo;
use alcom_core::templates::TauriImportDuplicated;

/// The template categories of the old UI (`ProjectTemplateCategory`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TemplateCategory {
    /// `com.anatawa12.vrc-get.*` templates shipped with ALCOM.
    Builtin,
    /// User-created `.alcomtemplate` templates (including unnamed ones).
    Alcom,
    /// VCC-created templates.
    Vcc,
}

/// The VCC template id prefix.
pub const VCC_TEMPLATE_PREFIX: &str = "com.anatawa12.vrc-get.vcc.";
/// The unnamed user template id prefix.
pub const UNNAMED_TEMPLATE_PREFIX: &str = "com.anatawa12.vrc-get.user.";
/// The builtin template id prefix.
pub const BUILTIN_TEMPLATE_PREFIX: &str = "com.anatawa12.vrc-get.";

/// The avatars/worlds/blank builtin template ids and their name keys.
pub const AVATARS_TEMPLATE_ID: &str = "com.anatawa12.vrc-get.vrchat.avatars";
/// The avatars template id's key.
pub const WORLDS_TEMPLATE_ID: &str = "com.anatawa12.vrc-get.vrchat.worlds";
/// The blank template id.
pub const BLANK_TEMPLATE_ID: &str = "com.anatawa12.vrc-get.blank";
/// The avatars template's name key.
pub const AVATARS_NAME_KEY: &str = "projects:template-name:avatars";
/// The worlds template's name key.
pub const WORLDS_NAME_KEY: &str = "projects:template-name:worlds";
/// The blank template's name key.
pub const BLANK_NAME_KEY: &str = "projects:template-name:blank";

/// The old `projectTemplateCategory`: the prefix cascade.
pub fn template_category(id: &str) -> TemplateCategory {
    if id.starts_with(VCC_TEMPLATE_PREFIX) {
        TemplateCategory::Vcc
    } else if id.starts_with(UNNAMED_TEMPLATE_PREFIX) {
        TemplateCategory::Alcom
    } else if id.starts_with(BUILTIN_TEMPLATE_PREFIX) {
        TemplateCategory::Builtin
    } else {
        TemplateCategory::Alcom
    }
}

/// The old `projectTemplateDisplayId`: unnamed and VCC templates have no
/// displayable id.
pub fn template_display_id(id: &str) -> Option<&str> {
    if id.starts_with(UNNAMED_TEMPLATE_PREFIX) || id.starts_with(VCC_TEMPLATE_PREFIX) {
        None
    } else {
        Some(id)
    }
}

/// The old `projectTemplateName`'s key for the three named builtin
/// templates; `None` falls back to the template's display name.
pub fn template_name_key(id: &str) -> Option<&'static str> {
    match id {
        AVATARS_TEMPLATE_ID => Some(AVATARS_NAME_KEY),
        WORLDS_TEMPLATE_ID => Some(WORLDS_NAME_KEY),
        BLANK_TEMPLATE_ID => Some(BLANK_NAME_KEY),
        _ => None,
    }
}

/// Parses the template's RFC3339 `update_date` into epoch milliseconds —
/// the old UI hands the string to `new Date(...)` and renders the result.
pub fn update_date_millis(update_date: Option<&str>) -> Option<i64> {
    use std::str::FromStr;
    let timestamp = jiff::Timestamp::from_str(update_date?).ok()?;
    let nanos = i64::from(timestamp.subsec_nanosecond());
    Some(timestamp.as_second().saturating_mul(1000) + nanos.div_euclid(1_000_000))
}

/// The old `templatesOrdered`: the categories in the old UI's order, each
/// with its favorite templates first and the rest after, both groups
/// stable in the load order. Returns indices into the template list.
pub fn templates_ordered(
    templates: &[TauriProjectTemplateInfo],
    favorites: &[String],
) -> Vec<usize> {
    let mut ordered = Vec::with_capacity(templates.len());
    for category in [
        TemplateCategory::Builtin,
        TemplateCategory::Alcom,
        TemplateCategory::Vcc,
    ] {
        for favorite in [true, false] {
            for (index, template) in templates.iter().enumerate() {
                if template_category(&template.id) == category
                    && favorites.iter().any(|id| id == &template.id) == favorite
                {
                    ordered.push(index);
                }
            }
        }
    }
    ordered
}

/// The favorite list after one toggle (the old mutation's `onMutate`
/// optimistic update): adding an already-favorite id and removing a
/// non-favorite id are both no-ops.
pub fn favorite_list_after(favorites: &[String], id: &str, favorite: bool) -> Vec<String> {
    let is_favorite = favorites.iter().any(|x| x == id);
    if favorite {
        if is_favorite {
            favorites.to_vec()
        } else {
            let mut next = favorites.to_vec();
            next.push(id.to_string());
            next
        }
    } else {
        favorites.iter().filter(|x| *x != id).cloned().collect()
    }
}

/// Whether the favorite star is disabled (VCC templates cannot be
/// favorited).
pub fn favorite_disabled(category: TemplateCategory) -> bool {
    category == TemplateCategory::Vcc
}

/// Whether the remove button is enabled (ALCOM templates only).
pub fn remove_enabled(category: TemplateCategory) -> bool {
    category == TemplateCategory::Alcom
}

/// The category column's label key.
pub fn category_label_key(category: TemplateCategory) -> &'static str {
    match category {
        TemplateCategory::Builtin => "templates:category:builtin",
        TemplateCategory::Alcom => "templates:category:alcom",
        TemplateCategory::Vcc => "templates:category:vcc",
    }
}

/// One entry of the row's ellipsis menu (the old
/// `TemplateDropdownMenu`'s per-category body).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TemplateMenuItem {
    /// `Edit Template` — the editor dialog is a logged seam (ticket #017
    /// scope: list, favorites, import/export).
    Edit,
    /// `Duplicate Template` — the editor dialog is a logged seam.
    Duplicate,
    /// `Export Template` — disabled while the template carries unity
    /// packages (the old emulated-disabled item with its tooltip).
    Export,
    /// `Open Template Directory` (VCC templates).
    OpenVcc,
}

/// The ellipsis menu's items per category: builtin renders a disabled
/// trigger (no menu); ALCOM renders edit/duplicate/export; VCC renders
/// open-template-directory. The export item's emulated-disabled state
/// comes from [`export_disabled`].
pub fn template_menu_items(category: TemplateCategory) -> Vec<TemplateMenuItem> {
    match category {
        TemplateCategory::Builtin => Vec::new(),
        TemplateCategory::Alcom => vec![
            TemplateMenuItem::Edit,
            TemplateMenuItem::Duplicate,
            TemplateMenuItem::Export,
        ],
        TemplateCategory::Vcc => vec![TemplateMenuItem::OpenVcc],
    }
}

/// Whether the export menu item is emulated-disabled (a template with
/// unity packages cannot be exported: not portable).
pub fn export_disabled(has_unitypackage: bool) -> bool {
    has_unitypackage
}

/// The toast count after the override dialog (the old
/// `overridden + result.imported`).
pub fn imported_count_after_override(imported: usize, overridden: usize) -> usize {
    imported + overridden
}

/// One row of the override dialog (the old `AskOverride`'s list item).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverrideRow {
    /// The locale key of the name line: plain or with-name-change.
    pub name_key: &'static str,
    /// The name line's values.
    pub values: Vec<(&'static str, String)>,
    /// The update-information line's values (`old_update`/`new_update`).
    pub info_values: Vec<(&'static str, String)>,
}

/// The unknown-date placeholder used for a missing update date.
pub const UNKNOWN_DATE_KEY: &str = "general:unknown date";

/// Builds one override dialog row from a duplicate (the old row's two
/// `<span>` lines). `date_format` renders the update dates
/// (`dateToString` or the unknown-date placeholder).
pub fn override_row(
    duplicate: &TauriImportDuplicated,
    date_format: impl Fn(Option<jiff::Timestamp>) -> String,
) -> OverrideRow {
    let name_key = if duplicate.existing_name == duplicate.importing_name {
        "templates:dialog:template name"
    } else {
        "templates:dialog:template name with name change"
    };
    let mut values = vec![("name", duplicate.existing_name.clone())];
    if name_key != "templates:dialog:template name" {
        values.push(("new_name", duplicate.importing_name.clone()));
    }
    OverrideRow {
        name_key,
        values,
        info_values: vec![
            ("old_update", date_format(duplicate.existing_update_date)),
            ("new_update", date_format(duplicate.importing_update_date)),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::str::FromStr;

    fn template(id: &str) -> TauriProjectTemplateInfo {
        TauriProjectTemplateInfo {
            display_name: id.to_string(),
            id: id.to_string(),
            unity_versions: vec![],
            update_date: None,
            has_unitypackage: false,
            source_path: None,
            available: true,
        }
    }

    #[test]
    fn category_follows_the_prefix_cascade() {
        assert_eq!(
            template_category(&(VCC_TEMPLATE_PREFIX.to_string() + "x")),
            TemplateCategory::Vcc
        );
        assert_eq!(
            template_category(&(UNNAMED_TEMPLATE_PREFIX.to_string() + "x")),
            TemplateCategory::Alcom
        );
        assert_eq!(
            template_category(BLANK_TEMPLATE_ID),
            TemplateCategory::Builtin
        );
        assert_eq!(
            template_category("com.example.user"),
            TemplateCategory::Alcom
        );
        assert_eq!(
            template_category(&(BUILTIN_TEMPLATE_PREFIX.to_string() + "x")),
            TemplateCategory::Builtin
        );
    }

    #[test]
    fn display_id_hides_unnamed_and_vcc_ids() {
        assert_eq!(template_display_id("blank-world"), Some("blank-world"));
        let builtin_id = BUILTIN_TEMPLATE_PREFIX.to_string() + "x";
        assert_eq!(template_display_id(&builtin_id), Some(builtin_id.as_str()));
        assert_eq!(
            template_display_id(&(UNNAMED_TEMPLATE_PREFIX.to_string() + "x")),
            None
        );
        assert_eq!(
            template_display_id(&(VCC_TEMPLATE_PREFIX.to_string() + "x")),
            None
        );
    }

    #[test]
    fn name_keys_cover_the_three_named_builtins() {
        assert_eq!(
            template_name_key(AVATARS_TEMPLATE_ID),
            Some(AVATARS_NAME_KEY)
        );
        assert_eq!(template_name_key(WORLDS_TEMPLATE_ID), Some(WORLDS_NAME_KEY));
        assert_eq!(template_name_key(BLANK_TEMPLATE_ID), Some(BLANK_NAME_KEY));
        assert_eq!(template_name_key("blank-world"), None);
    }

    #[test]
    fn ordering_groups_by_category_then_favorite_stably() {
        let templates = vec![
            template("com.anatawa12.vrc-get.vcc.a"),                // vcc
            template("user-template"),                              // alcom
            template(BLANK_TEMPLATE_ID),                            // builtin
            template(&(VCC_TEMPLATE_PREFIX.to_string() + "b")),     // vcc
            template("other-alcom"),                                // alcom
            template(&(BUILTIN_TEMPLATE_PREFIX.to_string() + "z")), // builtin
        ];
        // favorite the second alcom and the first vcc
        let favorites = vec![
            "other-alcom".to_string(),
            "com.anatawa12.vrc-get.vcc.a".to_string(),
        ];
        let ordered = templates_ordered(&templates, &favorites);
        let ids: Vec<&str> = ordered.iter().map(|i| templates[*i].id.as_str()).collect();
        assert_eq!(
            ids,
            vec![
                BLANK_TEMPLATE_ID,
                (BUILTIN_TEMPLATE_PREFIX.to_string() + "z").as_str(),
                "other-alcom",
                "user-template",
                "com.anatawa12.vrc-get.vcc.a",
                (VCC_TEMPLATE_PREFIX.to_string() + "b").as_str(),
            ]
        );
    }

    #[test]
    fn favorite_toggle_is_idempotent_like_the_old_optimistic_update() {
        let favorites = vec!["a".to_string()];
        // adding an existing favorite is a no-op
        assert_eq!(
            favorite_list_after(&favorites, "a", true),
            vec!["a".to_string()]
        );
        // removing adds nothing
        assert_eq!(
            favorite_list_after(&favorites, "b", false),
            vec!["a".to_string()]
        );
        // adding a new one appends
        assert_eq!(
            favorite_list_after(&favorites, "b", true),
            vec!["a".to_string(), "b".to_string()]
        );
        // removing an existing one drops it
        assert_eq!(
            favorite_list_after(&favorites, "a", false),
            Vec::<String>::new()
        );
    }

    #[test]
    fn row_actions_gate_on_the_category() {
        assert!(favorite_disabled(TemplateCategory::Vcc));
        assert!(!favorite_disabled(TemplateCategory::Alcom));
        assert!(remove_enabled(TemplateCategory::Alcom));
        assert!(!remove_enabled(TemplateCategory::Builtin));
        assert!(!remove_enabled(TemplateCategory::Vcc));
        assert_eq!(
            template_menu_items(TemplateCategory::Builtin),
            Vec::<TemplateMenuItem>::new()
        );
        assert_eq!(
            template_menu_items(TemplateCategory::Alcom),
            vec![
                TemplateMenuItem::Edit,
                TemplateMenuItem::Duplicate,
                TemplateMenuItem::Export
            ]
        );
        assert_eq!(
            template_menu_items(TemplateCategory::Vcc),
            vec![TemplateMenuItem::OpenVcc]
        );
        assert!(export_disabled(true));
        assert!(!export_disabled(false));
    }

    #[test]
    fn import_toast_count_after_override() {
        assert_eq!(imported_count_after_override(3, 2), 5);
    }

    #[test]
    fn override_rows_carry_the_name_and_update_lines() {
        let duplicate = TauriImportDuplicated {
            id: "x".into(),
            existing_path: "/tmp/x".into(),
            existing_name: "Old".into(),
            existing_update_date: Some(jiff::Timestamp::from_str("2026-01-01T00:00:00Z").unwrap()),
            importing_name: "New".into(),
            importing_update_date: None,
            data: Vec::new(),
        };
        let row = override_row(&duplicate, |date| {
            date.map(|x| x.to_string())
                .unwrap_or_else(|| "unknown".into())
        });
        assert_eq!(
            row.name_key,
            "templates:dialog:template name with name change"
        );
        assert_eq!(row.values[0], ("name", "Old".to_string()));
        assert_eq!(row.values[1], ("new_name", "New".to_string()));
        assert_eq!(
            row.info_values[0],
            (
                "old_update",
                jiff::Timestamp::from_str("2026-01-01T00:00:00Z")
                    .unwrap()
                    .to_string()
            )
        );
        assert_eq!(row.info_values[1], ("new_update", "unknown".to_string()));

        let same = TauriImportDuplicated {
            existing_name: "Same".into(),
            importing_name: "Same".into(),
            ..duplicate.clone()
        };
        let row = override_row(&same, |date| {
            date.map(|x| x.to_string())
                .unwrap_or_else(|| "unknown".into())
        });
        assert_eq!(row.name_key, "templates:dialog:template name");
        assert_eq!(row.values.len(), 1);
    }
}
