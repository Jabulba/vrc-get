// SPDX-License-Identifier: MPL-2.0

//! A template describes requirements. Only VPM can decide which exact
//! versions, including transitive dependencies, a project will receive.

use super::*;
use crate::{app::AppEnv, i18n::Language};
use alcom_core::{
    state::TemplatesState,
    templates::{AlcomTemplate, ProjectTemplateInfo},
};
use indexmap::IndexMap;
use std::{
    collections::{BTreeMap, HashSet},
    path::{Path, PathBuf},
    sync::Arc,
};
use vrc_get_vpm::{
    PackageCollection as _, PackageInfo,
    environment::PackageCollection,
    version::{UnityVersion, Version, VersionRange},
};

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Kind {
    World,
    Avatar,
    #[default]
    Blank,
}

#[derive(Clone)]
pub(crate) struct Package {
    pub name: String,
    pub source: String,
    pub versions: Vec<Version>,
}

pub(crate) fn source(pkg: PackageInfo<'_>, lang: Language) -> &str {
    pkg.repo().map_or(lang.ui("common.user_packages"), |r| {
        r.name()
            .or_else(|| r.id())
            .unwrap_or(lang.ui("templates.repository"))
    })
}

#[derive(Default)]
pub(crate) struct Catalog {
    pub language: Language,
    pub entries: IndexMap<String, Entry>,
    pub packages: BTreeMap<String, Package>,
    pub installed: Vec<String>,
}

pub(crate) struct Entry {
    pub info: TauriProjectTemplateInfo,
    pub definition: Option<AlcomTemplate>,
    pub kind: Kind,
    pub base_name: String,
    pub contents: Contents,
    pub error: Option<String>,
}

#[derive(Default, Clone)]
pub(crate) struct Contents {
    pub packages: Vec<Item>,
    pub files: Vec<PathBuf>,
    pub missing: HashSet<PathBuf>,
}

#[derive(Clone)]
pub(crate) struct Item {
    pub id: String,
    pub name: String,
    pub source: String,
    pub version: String,
}

impl Contents {
    pub fn count(&self, lang: Language) -> String {
        let n = self.packages.len();
        let f = self.files.len();
        let mut text = lang.quantity("packages.count", n);
        if f != 0 {
            text.push_str(&format!(" · {}", lang.quantity("templates.file_count", f)));
        }
        text
    }
    pub fn empty(&self) -> bool {
        self.packages.is_empty() && self.files.is_empty()
    }
}

impl Entry {
    pub fn category(&self) -> TemplateCategory {
        template_category(&self.info.id)
    }
    pub fn usable(&self) -> bool {
        self.error.is_none() && self.info.available && !self.info.unity_versions.is_empty()
    }
    pub fn matches(&self, needle: &str, lang: Language) -> bool {
        let has = |s: &str| s.to_lowercase().contains(needle);
        needle.is_empty()
            || has(&self.info.display_name)
            || has(&self.info.id)
            || has(&self.base_name)
            || has(match self.category() {
                TemplateCategory::Builtin => lang.ui("common.built_in"),
                TemplateCategory::Alcom => lang.ui("common.custom"),
                TemplateCategory::Vcc => "VCC",
            })
            || self.info.unity_versions.iter().any(|v| has(v))
            || self
                .contents
                .files
                .iter()
                .any(|p| has(&p.to_string_lossy()))
            || self
                .contents
                .packages
                .iter()
                .any(|p| has(&p.id) || has(&p.name))
    }
}

impl Catalog {
    pub async fn load(
        env: AppEnv,
        templates: Arc<TemplatesState>,
        version: u32,
        lang: Language,
    ) -> anyhow::Result<Self> {
        let snapshot = templates.get_versioned(version).ok_or_else(|| {
            anyhow::anyhow!(lang.ui("templates.templates_changed_refresh_to_reload_them"))
        })?;
        let collection = match env.packages.get() {
            Some(cache) => cache.collection_arc(),
            None => {
                let settings = env.settings.load(&env.io).await?;
                Arc::new(PackageCollection::load_cache(&settings, &env.io).await?)
            }
        };
        let mut out = Self {
            language: lang,
            ..Self::default()
        };
        for p in collection.get_all_packages().filter(|p| !p.is_yanked()) {
            let pkg = out
                .packages
                .entry(p.name().to_owned())
                .or_insert_with(|| Package {
                    name: p
                        .display_name()
                        .filter(|s| !s.is_empty())
                        .unwrap_or(p.name())
                        .into(),
                    source: source(p, lang).into(),
                    versions: Vec::new(),
                });
            pkg.versions.push(p.version().clone());
        }
        for pkg in out.packages.values_mut() {
            pkg.versions.sort_unstable_by(|a, b| b.cmp(a));
            pkg.versions.dedup();
        }
        for t in snapshot.iter() {
            let entry = out.entry(t, &snapshot).await;
            if t.id == BLANK_TEMPLATE_ID {
                out.installed = entry.info.unity_versions.clone();
            }
            out.entries.insert(t.id.clone(), entry);
        }
        Ok(out)
    }

    /// The cache may be incomplete on first launch. Treat these as hints
    /// until New project resolves against the current repositories.
    pub fn requirement_warning(&self, id: &str, range: &VersionRange) -> Option<String> {
        let Some(package) = self.packages.get(id) else {
            return Some(self.language.message(
                "templates.cache_missing",
                crate::i18n::Values::new().var("id", id.to_string()),
            ));
        };
        if !package.versions.iter().any(|v| range.matches(v)) {
            return Some(
                self.language.message(
                    "templates.no_match",
                    crate::i18n::Values::new()
                        .var("name", package.name.to_string())
                        .var("range", range.to_string()),
                ),
            );
        }
        None
    }

    pub fn item(&self, id: &str, version: String) -> Item {
        let known = self.packages.get(id);
        Item {
            id: id.into(),
            name: known.map_or(id, |p| &p.name).to_owned(),
            source: known
                .map_or(self.language.ui("templates.not_in_cache"), |p| &p.source)
                .to_owned(),
            version,
        }
    }

    async fn entry(&self, t: &ProjectTemplateInfo, templates: &[ProjectTemplateInfo]) -> Entry {
        let info = TauriProjectTemplateInfo::from(t);
        let mut layers = Vec::new();
        let mut root = t;
        let mut error = None;
        let mut seen = HashSet::new();
        while let Some(definition) = &root.alcom_template {
            if !seen.insert(&root.id) {
                error = Some(self.language.ui("templates.base_cycle").into());
                break;
            }
            layers.push(definition);
            let Some(parent) = templates.iter().find(|v| v.id == definition.base) else {
                error = Some(self.language.ui("templates.choose_base").into());
                break;
            };
            root = parent;
        }
        let mut contents = Contents::default();
        let mut ranges: IndexMap<String, VersionRange> = IndexMap::new();
        let mut kind = match root.id.as_str() {
            WORLDS_TEMPLATE_ID => Kind::World,
            AVATARS_TEMPLATE_ID => Kind::Avatar,
            _ => Kind::Blank,
        };
        if root.id.starts_with(VCC_TEMPLATE_PREFIX)
            && let Some(path) = &root.source_path
        {
            match alcom_core::operations::load_project(path.to_string_lossy().into_owned()).await {
                Ok(project) => {
                    for id in project
                        .dependencies()
                        .chain(project.locked_packages().map(|p| p.name()))
                    {
                        if contents.packages.iter().any(|x| x.id == id) {
                            continue;
                        }
                        if id == "com.vrchat.avatars" {
                            kind = Kind::Avatar;
                        }
                        if id == "com.vrchat.worlds" {
                            kind = Kind::World;
                        }
                        contents.packages.push(
                            self.item(
                                id,
                                project
                                    .get_locked(id)
                                    .map(|p| p.version().to_string())
                                    .unwrap_or_else(|| "VCC".into()),
                            ),
                        );
                    }
                }
                Err(_) => {
                    error = Some(
                        self.language
                            .ui("templates.the_vcc_template_folder_is_unavailable")
                            .into(),
                    )
                }
            }
        } else if kind != Kind::Blank {
            // The bundled SDK templates request 3.x. Its Base dependency
            // is included here for discovery. The preview resolves the archive.
            for id in [
                "com.vrchat.base",
                if kind == Kind::World {
                    "com.vrchat.worlds"
                } else {
                    "com.vrchat.avatars"
                },
            ] {
                ranges.insert(id.into(), "3.x".parse().unwrap());
            }
        }
        for layer in layers.iter().rev() {
            for (id, range) in &layer.vpm_dependencies {
                ranges
                    .entry(id.clone())
                    .and_modify(|r| *r = range.intersect(r))
                    .or_insert_with(|| range.clone());
            }
            for path in &layer.unity_packages {
                if !tokio::fs::metadata(path).await.is_ok_and(|m| m.is_file()) {
                    contents.missing.insert(path.clone());
                    error.get_or_insert_with(|| {
                        self.language.message(
                            "templates.replace_file",
                            crate::i18n::Values::new().var("name", file_name(path).to_string()),
                        )
                    });
                }
                contents.files.push(path.clone());
            }
        }
        contents.packages.extend(
            ranges
                .into_iter()
                .map(|(id, range)| self.item(&id, range.to_string())),
        );
        if info.unity_versions.is_empty() && error.is_none() {
            error = Some(
                if root.id == BLANK_TEMPLATE_ID && root.unity_versions.is_empty() {
                    self.language.ui("templates.needs_editor")
                } else {
                    self.language
                        .ui("templates.no_unity_version_matches_this_template")
                }
                .into(),
            );
        }
        let base_name = if t.id.starts_with(VCC_TEMPLATE_PREFIX) {
            match kind {
                Kind::World => self.language.ui("common.world"),
                Kind::Avatar => self.language.ui("common.avatar"),
                Kind::Blank => "VCC",
            }
            .into()
        } else if let Some(def) = &t.alcom_template {
            templates
                .iter()
                .find(|x| x.id == def.base)
                .map(|x| x.display_name.clone())
                .unwrap_or_else(|| self.language.ui("templates.missing_base").into())
        } else {
            String::new()
        };
        Entry {
            info,
            definition: t.alcom_template.clone(),
            kind,
            contents,
            base_name,
            error,
        }
    }

    pub fn bases<'a>(&'a self, editing: Option<&str>) -> Vec<&'a Entry> {
        self.entries
            .values()
            .filter(|entry| {
                if template_display_id(&entry.info.id).is_none() || !entry.info.available {
                    return false;
                }
                let mut next = Some(*entry);
                while let Some(parent) = next {
                    if Some(parent.info.id.as_str()) == editing {
                        return false;
                    }
                    next = parent
                        .definition
                        .as_ref()
                        .and_then(|d| self.entries.get(&d.base));
                }
                true
            })
            .collect()
    }
}

pub fn file_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

/// Run the same resolver as project creation. Never import Unity assets, write
/// a VCC folder, register a project or run an installer during a preview.
pub async fn preview(
    env: AppEnv,
    templates: Arc<TemplatesState>,
    version: u32,
    id: String,
    unity: String,
) -> anyhow::Result<Contents> {
    let lang = env.language();
    let snapshot = templates
        .get_versioned(version)
        .ok_or_else(|| anyhow::anyhow!(lang.ui("templates.reopen_create")))?;
    let unity = UnityVersion::parse(&unity)
        .ok_or_else(|| anyhow::anyhow!(lang.ui("templates.select_a_unity_version")))?;
    let entry = snapshot
        .iter()
        .find(|t| t.id == id && t.available && t.unity_versions.contains(&unity))
        .ok_or_else(|| anyhow::anyhow!(lang.ui("templates.editor_unavailable")))?;
    let scratch = tempfile::tempdir()?;
    let project = if id.starts_with(VCC_TEMPLATE_PREFIX) {
        let path = entry
            .source_path
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!(lang.ui("templates.vcc_template_folder_missing")))?;
        alcom_core::operations::load_project(path.to_string_lossy().into_owned())
            .await
            .map_err(|e| anyhow::anyhow!("{e:?}"))?
    } else {
        let mut preview = snapshot.to_vec();
        for t in &mut preview {
            if let Some(def) = &mut t.alcom_template {
                def.unity_packages.clear();
            }
        }
        alcom_core::templates::create_project(
            &env.io,
            &preview,
            &id,
            scratch.path(),
            "Preview",
            unity,
        )
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?
    };
    let packages = env
        .packages
        .load_fully(&env.settings, &env.io, &env.http, &env.config)
        .await?;
    let changes = project.resolve_request(packages.collection()).await?;
    let mut items = BTreeMap::new();
    for (id, pkg) in project.installed_packages() {
        items.insert(
            id.to_owned(),
            Item {
                id: id.into(),
                name: pkg.display_name().unwrap_or(id).to_owned(),
                source: "VCC".into(),
                version: pkg.version().to_string(),
            },
        );
    }
    for (id, change) in changes.package_changes() {
        if let Some(pkg) = change.as_install().and_then(|i| i.install_package()) {
            items.insert(
                id.to_string(),
                Item {
                    id: id.to_string(),
                    name: pkg.display_name().unwrap_or(id).into(),
                    source: source(pkg, lang).into(),
                    version: pkg.version().to_string(),
                },
            );
        } else if change.as_remove().is_some() {
            items.remove(id.as_ref());
        }
    }
    Ok(Contents {
        packages: items.into_values().collect(),
        ..Default::default()
    })
}
