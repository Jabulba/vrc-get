/*
 * Copyright (c) 2023 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! Save, remove and locate templates in the native app's template cache.
//! GPUI reviews imports and exports in `packages::templates::editor`.

use crate::error::RustError;
use crate::state::{GuiConfigState, TemplatesState};
use crate::templates::{
    AlcomTemplate, new_user_template_id, save_template_file, serialize_alcom_template,
};
use crate::utils::trash_delete;
use log::{error, info};
use std::path::PathBuf;
use std::str::FromStr;
use vrc_get_vpm::io::{DefaultEnvironmentIo, IoTrait};
use vrc_get_vpm::version::VersionRange;

/// Finds the template to export by `id` and returns its display name (for the
/// file dialog's default name) and the resolved source path.
///
/// Errors when the template is unknown or has no source path (a builtin
/// template cannot be exported).
pub fn prepare_template_export(
    templates: &TemplatesState,
    io: &DefaultEnvironmentIo,
    id: &str,
) -> Result<(String, PathBuf), RustError> {
    let templates = templates.get();
    let Some(template) = templates
        .as_ref()
        .and_then(|x| x.iter().find(|x| x.id == id))
        .take_if(|x| x.source_path.is_some())
    else {
        return Err(RustError::unrecoverable_str(
            "Template with such id not found (this is bug)",
        ));
    };

    Ok((
        template.display_name.clone(),
        io.resolve(template.source_path.as_ref().unwrap()),
    ))
}

/// Save and return the ID so the editor can reveal the new template even
/// when other templates share its display name.
#[allow(clippy::too_many_arguments)]
pub async fn save_template_with_id(
    templates: &TemplatesState,
    io: &DefaultEnvironmentIo,
    id: Option<String>,
    base: String,
    name: String,
    unity_range: String,
    vpm_packages: Vec<(String, String)>,
    unity_packages: Vec<String>,
) -> Result<String, RustError> {
    let saved_id = id.clone().unwrap_or_else(new_user_template_id);
    let template = AlcomTemplate {
        display_name: name.clone(),
        update_date: Some(jiff::Timestamp::now()),
        id: Some(saved_id.clone()),
        base,
        unity_version: Some(VersionRange::from_str(&unity_range).map_err(|x| {
            RustError::unrecoverable_str(format!("Bad Unity Version Range ({unity_range}): {x}"))
        })?),
        vpm_dependencies: vpm_packages
            .into_iter()
            .map(|(pkg, range)| {
                Ok::<_, RustError>((
                    pkg,
                    VersionRange::from_str(&range).map_err(|x| {
                        RustError::unrecoverable_str(format!("Bad Version Range ({range}): {x}"))
                    })?,
                ))
            })
            .collect::<Result<_, _>>()?,
        unity_packages: unity_packages.into_iter().map(PathBuf::from).collect(),
    };

    let template = serialize_alcom_template(template)
        .map_err(|x| RustError::unrecoverable_str(format!("Failed to serialize template: {x}")))?;

    if let Some(id) = id {
        // There is id; overwrite existing one
        let templates = templates.get();
        let Some(source_path) = templates
            .as_ref()
            .and_then(|x| x.iter().find(|x| x.id == id))
            .and_then(|x| x.source_path.as_ref())
        else {
            return Err(RustError::unrecoverable_str(
                "Template with such id not found (this is bug)",
            ));
        };
        info!(
            "updating template {name} ({id}) at {source_path}",
            id = id,
            source_path = source_path.display()
        );
        io.write_sync(source_path, &template).await?;
    } else {
        // No id; create new one
        info!("saving new template {name}");
        save_template_file(io, &name, &template).await?;
    }

    Ok(saved_id)
}

/// Removes the template file with `id` from the template directory.
pub async fn remove_template(
    templates: &TemplatesState,
    io: &DefaultEnvironmentIo,
    id: &str,
) -> Result<(), RustError> {
    match templates
        .get()
        .as_ref()
        .and_then(|x| x.iter().find(|x| x.id == id))
        .take_if(|x| x.alcom_template.is_some())
        .take_if(|x| x.source_path.is_some())
    {
        None => Err(RustError::unrecoverable_str(
            "Template with such id not found (this is bug)",
        )),
        Some(template) => {
            info!("deleting template {id}");
            let template = io.resolve(template.source_path.as_ref().unwrap());
            if let Err(err) = trash_delete(template.clone()).await {
                error!("failed to remove template: {err}");
                return Err(RustError::unrecoverable_str(format!(
                    "Failed to remove template: {err}"
                )));
            }
            info!("removed template: {path}", path = template.display());
            Ok(())
        }
    }
}

/// Adds or removes a template id from the favorite-templates list of the GUI config.
///
/// Adding an already-favorite id is a no-op; removing a non-favorite id is a
/// no-op as well. The list is persisted with the rest of the GUI config.
pub async fn set_template_favorite(
    config: &GuiConfigState,
    template_id: &str,
    favorite: bool,
) -> Result<(), RustError> {
    let mut config = config.load_mut().await?;
    if favorite {
        if !config.favorite_templates.iter().any(|x| x == template_id) {
            config.favorite_templates.push(template_id.to_string());
        }
    } else {
        config.favorite_templates.retain(|name| name != template_id);
    }
    config.save().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::operations::test_util::temp_env;
    use crate::templates::ProjectTemplateInfo;
    use indexmap::IndexMap;

    fn test_template(id: &str, source_path: Option<PathBuf>) -> ProjectTemplateInfo {
        ProjectTemplateInfo {
            display_name: format!("Template {id}"),
            id: id.to_string(),
            unity_versions: vec![],
            update_date: None,
            alcom_template: Some(AlcomTemplate {
                display_name: format!("Template {id}"),
                update_date: None,
                id: Some(id.to_string()),
                base: "com.anatawa12.vrc-get.vrchat.avatars".to_string(),
                unity_version: None,
                vpm_dependencies: IndexMap::new(),
                unity_packages: vec![],
            }),
            source_path,
            available: true,
        }
    }

    #[tokio::test]
    async fn save_template_creates_a_new_template_file() {
        let (dir, io) = temp_env();
        let templates = TemplatesState::new();

        let id = save_template_with_id(
            &templates,
            &io,
            None,
            "com.anatawa12.vrc-get.vrchat.avatars".to_string(),
            "Test Template".to_string(),
            "2022.3.22f1".to_string(),
            vec![],
            vec![],
        )
        .await
        .unwrap();

        // save_template_file sanitizes the name and writes under vrc-get/templates
        let written = dir
            .path()
            .join("vrc-get/templates/Test Template.alcomtemplate");
        let stored = crate::templates::load_template(&io, &written)
            .await
            .unwrap();
        assert_eq!(stored.id.as_deref(), Some(id.as_str()));
    }

    #[tokio::test]
    async fn save_template_rejects_bad_version_ranges() {
        let (_dir, io) = temp_env();
        let templates = TemplatesState::new();

        let err = save_template_with_id(
            &templates,
            &io,
            None,
            "base".to_string(),
            "Name".to_string(),
            "not a version range".to_string(),
            vec![],
            vec![],
        )
        .await
        .unwrap_err();
        assert!(
            matches!(err, RustError::Unrecoverable { ref message } if message.starts_with("Bad Unity Version Range")),
            "unexpected error: {err:?}"
        );
    }

    #[tokio::test]
    async fn prepare_template_export_resolves_the_reviewed_source() {
        let (dir, io) = temp_env();
        let templates = TemplatesState::new();

        // an io-relative source path, like load_alcom_templates produces
        let source_rel = PathBuf::from("vrc-get/templates/test.alcomtemplate");
        tokio::fs::create_dir_all(dir.path().join("vrc-get/templates"))
            .await
            .unwrap();
        tokio::fs::write(dir.path().join(&source_rel), b"template-bytes")
            .await
            .unwrap();

        templates.save(vec![test_template(
            "com.example.template",
            Some(source_rel),
        )]);

        let (display_name, source) =
            prepare_template_export(&templates, &io, "com.example.template").unwrap();
        assert_eq!(display_name, "Template com.example.template");
        assert_eq!(
            source,
            dir.path().join("vrc-get/templates/test.alcomtemplate")
        );
    }

    #[tokio::test]
    async fn prepare_template_export_errors_for_unknown_or_unexportable() {
        let (_dir, io) = temp_env();
        let templates = TemplatesState::new();
        // a builtin template has no source path
        templates.save(vec![test_template("com.example.builtin", None)]);

        assert!(prepare_template_export(&templates, &io, "com.example.missing").is_err());
        assert!(prepare_template_export(&templates, &io, "com.example.builtin").is_err());
    }

    #[tokio::test]
    async fn remove_template_errors_for_unknown_id() {
        let (_dir, io) = temp_env();
        let templates = TemplatesState::new();
        templates.save(vec![]);

        // unknown id errors before touching the trash
        let err = remove_template(&templates, &io, "com.example.missing")
            .await
            .unwrap_err();
        assert!(
            matches!(err, RustError::Unrecoverable { ref message } if message == "Template with such id not found (this is bug)"),
            "unexpected error: {err:?}"
        );
    }

    #[tokio::test]
    async fn set_template_favorite_updates_the_favorite_set() {
        let (_dir, io) = temp_env();
        let config = GuiConfigState::new_load(&io).await.unwrap();

        // adding persists the favorite
        set_template_favorite(&config, "com.example.template", true)
            .await
            .unwrap();
        assert_eq!(
            config.get().favorite_templates,
            vec!["com.example.template".to_string()]
        );

        // adding twice does not duplicate the entry
        set_template_favorite(&config, "com.example.template", true)
            .await
            .unwrap();
        assert_eq!(
            config.get().favorite_templates,
            vec!["com.example.template".to_string()]
        );

        // removing drops the entry
        set_template_favorite(&config, "com.example.template", false)
            .await
            .unwrap();
        assert!(config.get().favorite_templates.is_empty());

        // removing a non-favorite is a no-op
        set_template_favorite(&config, "com.example.other", false)
            .await
            .unwrap();
        assert!(config.get().favorite_templates.is_empty());

        // the state survives a reload from the config file
        set_template_favorite(&config, "com.example.template", true)
            .await
            .unwrap();
        drop(config);
        let reloaded = GuiConfigState::new_load(&io).await.unwrap();
        assert_eq!(
            reloaded.get().favorite_templates,
            vec!["com.example.template".to_string()]
        );
    }
}
