/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL-2.0.
 */

//! Template categories, display IDs, ordering and favorites.

pub(crate) mod catalog;
pub(crate) mod editor;

use alcom_core::operations::projects::TauriProjectTemplateInfo;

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

/// The built-in avatars template ID.
pub const AVATARS_TEMPLATE_ID: &str = "com.anatawa12.vrc-get.vrchat.avatars";
/// The built-in worlds template ID.
pub const WORLDS_TEMPLATE_ID: &str = "com.anatawa12.vrc-get.vrchat.worlds";
/// The blank template id.
pub const BLANK_TEMPLATE_ID: &str = "com.anatawa12.vrc-get.blank";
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

#[cfg(test)]
mod tests {
    use super::*;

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
}
