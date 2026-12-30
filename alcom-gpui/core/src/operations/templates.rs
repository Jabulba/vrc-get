/*
 * Copyright (c) 2023 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! Operations over the project-template state.
//!
//! The `.alcomtemplate` reading/writing and the import logic live in
//! [`crate::templates`]; these functions add the state-aware operations the
//! UIs drive. The file pickers stay in the GUIs: `prepare_template_export`
//! returns the display name and resolved source path so the GUI can show a
//! dialog and then copy with [`export_template_file`].

use crate::error::RustError;
use crate::state::{GuiConfigState, TemplatesState};
use crate::templates::{
    AlcomTemplate, TauriImportDuplicated, new_user_template_id, save_template_file,
    serialize_alcom_template,
};
use crate::utils::trash_delete;
use indexmap::IndexMap;
use log::{error, info};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::str::FromStr;
use vrc_get_vpm::io::{DefaultEnvironmentIo, IoTrait};
use vrc_get_vpm::version::VersionRange;

#[derive(Deserialize, Serialize, Debug)]
pub struct TauriAlcomTemplate {
    pub display_name: String,
    pub base: String,
    pub unity_version: Option<String>,
    pub vpm_dependencies: IndexMap<String, String>,
    pub unity_packages: Vec<String>,
}

impl From<&AlcomTemplate> for TauriAlcomTemplate {
    fn from(value: &AlcomTemplate) -> Self {
        Self {
            display_name: value.display_name.clone(),
            base: value.base.clone(),
            unity_version: (value.unity_version.as_ref()).map(|x| x.to_string()),
            vpm_dependencies: (value.vpm_dependencies.iter())
                .map(|(pkg, range)| (pkg.clone(), range.to_string()))
                .collect(),
            unity_packages: (value.unity_packages.iter())
                .map(|x| x.to_string_lossy().into_owned())
                .collect(),
        }
    }
}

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

/// Copies the prepared template file to `dest`.
pub async fn export_template_file(source: &Path, dest: &Path, id: &str) -> Result<(), RustError> {
    info!(
        "exporting template {id} to {dest}",
        id = id,
        dest = dest.display()
    );

    tokio::fs::copy(source, dest).await?;

    Ok(())
}

/// Returns the [`TauriAlcomTemplate`] for the template with `id`.
pub fn get_alcom_template(
    templates: &TemplatesState,
    id: &str,
) -> Result<TauriAlcomTemplate, RustError> {
    match templates
        .get()
        .as_ref()
        .and_then(|x| x.iter().find(|x| x.id == id))
        .and_then(|x| x.alcom_template.as_ref())
    {
        None => Err(RustError::unrecoverable_str(
            "Template with such id not found (this is bug)",
        )),
        Some(template) => Ok(template.into()),
    }
}

/// Saves a template, overwriting the existing file when `id` is given or
/// creating a new file otherwise.
#[allow(clippy::too_many_arguments)]
pub async fn save_template(
    templates: &TemplatesState,
    io: &DefaultEnvironmentIo,
    id: Option<String>,
    base: String,
    name: String,
    unity_range: String,
    vpm_packages: Vec<(String, String)>,
    unity_packages: Vec<String>,
) -> Result<(), RustError> {
    save_template_with_id(
        templates,
        io,
        id,
        base,
        name,
        unity_range,
        vpm_packages,
        unity_packages,
    )
    .await
    .map(|_| ())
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

/// Overwrites the existing template files with the imported data, returning
/// how many files were written.
pub async fn import_template_override(
    io: &DefaultEnvironmentIo,
    import_override: Vec<TauriImportDuplicated>,
) -> Result<usize, RustError> {
    let mut imported = 0;

    for duplicate in import_override {
        info!(
            "overriding template {id} at {existing_path}",
            id = duplicate.id,
            existing_path = duplicate.existing_path.display(),
        );
        match io
            .write_sync(&duplicate.existing_path, &duplicate.data)
            .await
        {
            Ok(()) => {
                imported += 1;
            }
            Err(e) => {
                log::error!(
                    "Failed to save imported template: {}: {e}",
                    duplicate
                        .existing_path
                        .file_name()
                        .unwrap()
                        .to_string_lossy()
                );
                continue;
            }
        };
    }

    Ok(imported)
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

        save_template(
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
        assert!(written.exists(), "template file was not written");
    }

    #[tokio::test]
    async fn save_template_rejects_bad_version_ranges() {
        let (_dir, io) = temp_env();
        let templates = TemplatesState::new();

        let err = save_template(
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

    #[test]
    fn get_alcom_template_returns_dto_for_known_id() {
        let templates = TemplatesState::new();
        templates.save(vec![test_template("com.example.template", None)]);

        let dto = get_alcom_template(&templates, "com.example.template").unwrap();
        assert_eq!(dto.display_name, "Template com.example.template");
        assert_eq!(dto.base, "com.anatawa12.vrc-get.vrchat.avatars");
        assert!(dto.unity_version.is_none());
        assert!(dto.vpm_dependencies.is_empty());
        assert!(dto.unity_packages.is_empty());
    }

    #[test]
    fn get_alcom_template_errors_for_unknown_id() {
        let templates = TemplatesState::new();
        templates.save(vec![test_template("com.example.template", None)]);

        let err = get_alcom_template(&templates, "com.example.missing").unwrap_err();
        assert!(
            matches!(err, RustError::Unrecoverable { ref message } if message == "Template with such id not found (this is bug)"),
            "unexpected error: {err:?}"
        );
    }

    #[tokio::test]
    async fn prepare_and_export_template_copies_the_source_file() {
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

        let dest = dir.path().join("exported.alcomtemplate");
        export_template_file(&source, &dest, "com.example.template")
            .await
            .unwrap();
        assert_eq!(tokio::fs::read(&dest).await.unwrap(), b"template-bytes");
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
    async fn import_template_override_writes_the_files() {
        let (dir, io) = temp_env();

        let existing = dir.path().join("existing.alcomtemplate");
        let duplicate = TauriImportDuplicated {
            id: "com.example.template".to_string(),
            existing_path: existing.clone(),
            existing_name: "Existing".to_string(),
            existing_update_date: None,
            importing_name: "Importing".to_string(),
            importing_update_date: None,
            data: b"new-bytes".to_vec(),
        };

        let imported = import_template_override(&io, vec![duplicate])
            .await
            .unwrap();
        assert_eq!(imported, 1);
        assert_eq!(tokio::fs::read(&existing).await.unwrap(), b"new-bytes");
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
