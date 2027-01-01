// SPDX-License-Identifier: MPL-2.0

use super::{catalog::*, *};
use crate::app::AppEnv;
use alcom_core::{
    state::TemplatesState,
    templates::{AlcomTemplate, load_alcom_templates, parse_alcom_template, save_template_file},
};
use indexmap::IndexMap;
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::Arc,
};
use vrc_get_vpm::{
    io::IoTrait,
    version::{UnityVersion, VersionRange},
};

#[derive(Clone)]
pub(crate) struct Draft {
    pub id: Option<String>,
    pub duplicate: bool,
    pub name: String,
    pub base: String,
    pub unity: String,
    pub packages: IndexMap<String, String>,
    pub files: Vec<PathBuf>,
    pub custom_unity: bool,
    pub custom: HashSet<String>,
    pub picking: bool,
    pub query: String,
    pub inherited: bool,
}

impl Draft {
    pub fn new(entry: Option<&Entry>, duplicate: bool, lang: crate::i18n::Language) -> Self {
        let def = entry.and_then(|e| e.definition.as_ref());
        let mut name = def.map(|d| d.display_name.clone()).unwrap_or_default();
        if duplicate {
            name = lang.message(
                "templates.copy_name",
                crate::i18n::Values::new().var("name", name),
            );
        }
        Self {
            id: entry.filter(|_| !duplicate).map(|e| e.info.id.clone()),
            duplicate,
            name,
            base: def
                .map(|d| d.base.clone())
                .unwrap_or_else(|| BLANK_TEMPLATE_ID.into()),
            unity: def
                .and_then(|d| d.unity_version.as_ref())
                .map(|v| v.to_string())
                .unwrap_or_else(|| "*".into()),
            packages: def
                .map(|d| {
                    d.vpm_dependencies
                        .iter()
                        .map(|(id, r)| (id.clone(), r.to_string()))
                        .collect()
                })
                .unwrap_or_default(),
            files: def.map(|d| d.unity_packages.clone()).unwrap_or_default(),
            custom_unity: false,
            custom: Default::default(),
            query: String::new(),
            picking: false,
            inherited: false,
        }
    }

    pub fn versions(&self, catalog: &Catalog) -> Vec<String> {
        let Ok(range) = self.unity.trim().parse::<VersionRange>() else {
            return vec![];
        };
        let Some(base) = catalog.entries.get(&self.base) else {
            return vec![];
        };
        base.info
            .unity_versions
            .iter()
            .filter(|v| UnityVersion::parse(v).is_some_and(|v| range.matches(&v.as_semver())))
            .cloned()
            .collect()
    }

    pub fn error(&self, catalog: &Catalog) -> Option<&'static str> {
        if !catalog
            .bases(self.id.as_deref())
            .iter()
            .any(|e| e.info.id == self.base)
        {
            return Some(
                catalog
                    .language
                    .ui("templates.choose_an_available_base_template"),
            );
        }
        if self.unity.trim().is_empty()
            || self.unity.trim().parse::<VersionRange>().is_err()
            || self.unity.contains('+')
        {
            return Some(catalog.language.ui("templates.unity_range_hint"));
        }
        if self.versions(catalog).is_empty() {
            return Some(catalog.language.ui("templates.no_compatible_editor"));
        }
        if self
            .packages
            .values()
            .any(|v| v.trim().is_empty() || v.trim().parse::<VersionRange>().is_err())
        {
            return Some(catalog.language.ui("templates.version_range_hint"));
        }
        None
    }

    pub async fn save(
        self,
        env: AppEnv,
        templates: Arc<TemplatesState>,
    ) -> Result<String, alcom_core::error::RustError> {
        alcom_core::operations::templates::save_template_with_id(
            &templates,
            &env.io,
            self.id,
            self.base,
            self.name.trim().to_owned(),
            self.unity.trim().to_owned(),
            self.packages
                .into_iter()
                .map(|(id, v)| (id, v.trim().to_owned()))
                .collect(),
            self.files
                .into_iter()
                .map(|p| p.to_string_lossy().into_owned())
                .collect(),
        )
        .await
    }
}

pub(crate) fn ranges(versions: impl Iterator<Item = String>, unity: bool) -> Vec<String> {
    let mut list = indexmap::IndexSet::new();
    list.insert("*".to_owned());
    for version in versions {
        let mut parts = version.split('.');
        if let (Some(major), Some(minor)) = (parts.next(), parts.next()) {
            list.insert(format!("{major}.x"));
            list.insert(format!("{major}.{minor}.x"));
        }
        if !unity && list.len() <= 4 {
            list.insert(format!(">={version}"));
            list.insert(format!("^{version}"));
        }
        list.insert(version);
    }
    list.into_iter().collect()
}

#[derive(Clone)]
pub(crate) struct Candidate {
    pub name: String,
    pub id: Option<String>,
    pub date: Option<String>,
    pub base: String,
    pub previous: Option<String>,
    pub issue: Option<String>,
    pub selected: bool,
    pub data: Option<Arc<[u8]>>,
    // Only an existing file read from ALCOM's template directory can be replaced.
    pub existing: Option<PathBuf>,
}

impl Candidate {
    fn invalid(path: &std::path::Path, message: &str) -> Self {
        Self {
            name: file_name(path),
            id: None,
            date: None,
            base: String::new(),
            previous: None,
            issue: Some(message.into()),
            selected: false,
            data: None,
            existing: None,
        }
    }
}

pub(crate) async fn review_import(
    env: AppEnv,
    paths: Vec<PathBuf>,
    catalog: Arc<Catalog>,
) -> Vec<Candidate> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    let installed = installed_templates(&env).await;
    for path in paths {
        let Ok(data) = tokio::fs::read(&path).await else {
            out.push(Candidate::invalid(
                &path,
                env.language().ui("templates.couldnt_read_this_file"),
            ));
            continue;
        };
        let Ok(t) = parse_alcom_template(&data) else {
            out.push(Candidate::invalid(
                &path,
                env.language().ui("templates.invalid_alcomtemplate_file"),
            ));
            continue;
        };
        if let Some(id) = &t.id
            && !seen.insert(id.clone())
        {
            out.push(Candidate::invalid(
                &path,
                env.language()
                    .ui("templates.duplicate_id_in_this_selection"),
            ));
            continue;
        }
        let old = t.id.as_ref().and_then(|id| installed.get(id));
        let mut issue = None;
        if let Some(base) = catalog.entries.get(&t.base) {
            if !base.info.available
                || !base.info.unity_versions.iter().any(|v| {
                    t.unity_version.as_ref().is_none_or(|r| {
                        UnityVersion::parse(v).is_some_and(|u| r.matches(&u.as_semver()))
                    })
                })
            {
                issue = Some(
                    env.language()
                        .ui("templates.check_base_template_unity_versions")
                        .into(),
                );
            }
        } else {
            issue = Some(env.language().ui("templates.base_template_missing").into());
        }
        if issue.is_none() {
            issue = t
                .vpm_dependencies
                .iter()
                .find_map(|(id, range)| catalog.requirement_warning(id, range));
        }
        for file in &t.unity_packages {
            if !tokio::fs::metadata(file).await.is_ok_and(|m| m.is_file()) {
                issue = Some(env.language().message(
                    "templates.replace_file",
                    crate::i18n::Values::new().var("name", file_name(file).to_string()),
                ));
                break;
            }
        }
        out.push(Candidate {
            name: t.display_name,
            id: t.id,
            date: t.update_date.map(|d| d.to_string()),
            base: t.base,
            previous: old.map(|(_, entry)| entry.display_name.clone()),
            existing: old.map(|(path, _)| path.clone()),
            selected: old.is_none() && issue.is_none(),
            issue,
            data: Some(data.into()),
        });
    }
    out
}

async fn installed_templates(env: &AppEnv) -> HashMap<String, (PathBuf, AlcomTemplate)> {
    load_alcom_templates(&env.io)
        .await
        .into_iter()
        .filter_map(|(path, t)| Some((t.id.clone()?, (path, t))))
        .collect()
}

#[derive(Default)]
pub(crate) struct ImportReport {
    pub count: usize,
    pub first_id: Option<String>,
    pub retry: Option<(Vec<Candidate>, String)>,
}

/// Check the whole selection before writing. A destination that changed
/// during review needs a new decision, even if it is the last item.
pub(crate) async fn import_selected(
    env: AppEnv,
    mut choices: Vec<Candidate>,
) -> anyhow::Result<ImportReport> {
    let installed = installed_templates(&env).await;
    let mut changed = false;
    for item in &mut choices {
        if item.data.is_none() {
            continue;
        }
        let current = item.id.as_ref().and_then(|id| installed.get(id));
        let path = current.map(|(path, _)| path);
        if item.existing.as_ref() != path {
            changed |= item.selected;
            item.selected = false;
            item.existing = path.cloned();
            item.previous = current.map(|(_, entry)| entry.display_name.clone());
        }
    }
    if changed {
        let message = env
            .language()
            .ui("templates.template_list_changed_review_selection_again");
        return Ok(ImportReport {
            retry: Some((choices, message.into())),
            ..Default::default()
        });
    }

    let mut report = ImportReport::default();
    let mut pending = choices.into_iter();
    let mut remaining = Vec::new();
    while let Some(item) = pending.next() {
        if !item.selected {
            remaining.push(item);
            continue;
        }
        let Some(data) = &item.data else { continue };
        let result = if let Some(path) = &item.existing {
            env.io.write_sync(path, data).await
        } else {
            save_template_file(&env.io, &item.name, data)
                .await
                .map(|_| ())
        };
        if let Err(error) = result {
            let message = format!("{}\n{error}", item.name);
            if report.count == 0 {
                anyhow::bail!(message);
            }
            // Keep the reviewed bytes for retry, excluding successful writes.
            remaining.push(item);
            remaining.extend(pending);
            report.retry = Some((remaining, message));
            break;
        }
        if report.count == 0 {
            report.first_id = item.id;
        }
        report.count += 1;
    }
    Ok(report)
}

pub(crate) struct Export {
    pub name: String,
    pub json: String,
    pub bytes: Arc<[u8]>,
}

pub(crate) async fn prepare_export(
    path: PathBuf,
    lang: crate::i18n::Language,
) -> anyhow::Result<Export> {
    let bytes = tokio::fs::read(path).await?;
    let template = parse_alcom_template(&bytes)?;
    anyhow::ensure!(
        template.unity_packages.is_empty(),
        lang.ui("templates.local_files_block_export")
    );
    let raw = bytes.split(|b| *b == 0).next().unwrap_or_default();
    let json = serde_json::to_string_pretty(&serde_json::from_slice::<serde_json::Value>(raw)?)?;
    let name = template
        .display_name
        .replace(['<', '>', ':', '"', '/', '\\', '|', '?', '*'], "_");
    Ok(Export {
        name: format!("{name}.alcomtemplate"),
        json,
        bytes: bytes.into(),
    })
}
