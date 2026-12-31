// SPDX-License-Identifier: MPL-2.0

//! Repository browsing and review state. The catalog is a projection of the
//! VPM cache. It stores header names only, never the saved request values.

use super::{
    repositories::{self, HeaderRow},
    *,
};
use alcom_core::{
    dto::TauriBasePackageInfo,
    operations::packages::{self as api, TauriParsedRepositories},
};
use gpui::ScrollHandle;
use std::collections::{HashMap, HashSet};
use url::Url;
use vrc_get_vpm::{VersionSelector, environment::PackageCollection};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Filter {
    #[default]
    All,
    Visible,
    Hidden,
}

pub(crate) struct Menu {
    pub id: String,
    pub position: Point<Pixels>,
    pub moves_only: bool,
    pub focus: FocusHandle,
}

struct RepositoryFiles {
    list: String,
    origin: String,
    error: Option<String>,
}

impl RepositoryFiles {
    async fn read(paths: Vec<PathBuf>, lang: crate::i18n::Language) -> Self {
        let mut list = String::new();
        let mut failed = 0;
        let mut loaded = 0;
        for path in &paths {
            match tokio::fs::read_to_string(path).await {
                Ok(contents) => {
                    if !list.is_empty() && !list.ends_with('\n') {
                        list.push('\n');
                    }
                    list.push_str(contents.trim_start_matches('\u{feff}'));
                    loaded += 1;
                }
                Err(_) => failed += 1,
            }
        }
        let origin = match paths.as_slice() {
            [path] => lang.message(
                "repositories.opened_from",
                crate::i18n::Values::new().var(
                    "name",
                    path.file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_string(),
                ),
            ),
            _ => lang.message(
                "repositories.read_files",
                crate::i18n::Values::new()
                    .var("loaded", loaded.to_string())
                    .var("total", paths.len().to_string()),
            ),
        };
        let error = match failed {
            0 if list.trim().is_empty() => {
                Some(lang.ui("repositories.the_repository_list_is_empty").into())
            }
            0 => None,

            n => Some(lang.quantity("repositories.unreadable", n)),
        };
        Self {
            list,
            origin,
            error,
        }
    }
}

#[derive(Default)]
pub(crate) struct Workspace {
    pub filter: Filter,
    pub scroll: ScrollHandle,
    pub expanded: Option<String>,
    pub(super) adding: Option<String>,
    pub reveal: Option<gpui::ScrollAnchor>,
    pub menu: Option<Menu>,
    pub handles: HashMap<String, FocusHandle>,
    pub catalog: Catalog,
    pub dialog_focus: Option<FocusHandle>,
    pub import_focus: Option<FocusHandle>,
    pub list: String,
    pub origin: Option<String>,
    reading: Option<Slot<(), RepositoryFiles>>,
    pub lines: Vec<usize>,
    pub invalid: Vec<usize>,
    pub excluded: HashSet<usize>,
    pub export: bool,
    pub include_headers: bool,
    pub error: Option<String>,
    catalog_task: Option<Slot<(), Catalog>>,
    pub(super) loaded: bool,
    pub(super) native: bool,
}

#[derive(Default)]
pub(crate) struct Catalog {
    pub packages: HashMap<String, Vec<TauriBasePackageInfo>>,
    pub headers: HashMap<String, Vec<String>>,
}

impl Catalog {
    pub(crate) fn packages_for(
        &self,
        id: &str,
        url: Option<&str>,
    ) -> Option<&[TauriBasePackageInfo]> {
        self.packages
            .get(id)
            .or_else(|| url.and_then(|url| self.packages.get(url)))
            .map(Vec::as_slice)
    }

    async fn load(env: AppEnv, refresh: bool) -> Result<Self, RustError> {
        if refresh {
            api::refetch_packages(
                &env.packages,
                &env.config,
                &env.settings,
                &env.io,
                &env.http,
            )
            .await?;
        }
        let settings = env.settings.load(&env.io).await?;
        let mut out = Self::default();
        for repo in settings.get_user_repos() {
            if let Some(id) = repo.id().or_else(|| repo.url().map(Url::as_str))
                && !repo.headers().is_empty()
            {
                out.headers.insert(
                    id.to_string(),
                    repo.headers().keys().map(|s| s.to_string()).collect(),
                );
            }
        }
        let collection = match env.packages.get() {
            Some(cache) => cache.collection_arc(),
            None => Arc::new(PackageCollection::load_cache(&settings, &env.io).await?),
        };
        for repo in collection.get_remote() {
            let Some(id) = repo.id().or_else(|| repo.url().map(Url::as_str)) else {
                continue;
            };
            let packages = repo
                .get_packages()
                .filter_map(|p| p.get_latest(VersionSelector::latest_for(None, true)))
                .filter(|p| !p.is_yanked())
                .map(TauriBasePackageInfo::new)
                .collect();
            out.packages.insert(id.to_owned(), packages);
        }
        Ok(out)
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Source<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub url: Option<&'a str>,
    /// Position in the custom list, distinct from the settings index.
    pub position: Option<usize>,
    pub visible: bool,
    pub packages: Option<&'a [TauriBasePackageInfo]>,
    pub headers: &'a [String],
}

#[derive(Default)]
pub(crate) struct Groups<'a> {
    pub counts: [usize; 3],
    pub builtin: Vec<Source<'a>>,
    pub custom: Vec<Source<'a>>,
}

impl<'a> Groups<'a> {
    pub fn new(
        info: &'a TauriRepositoriesInfo,
        catalog: &'a Catalog,
        query: &str,
        filter: Filter,
    ) -> Self {
        let mut groups = Self::default();
        let query = query.trim().to_lowercase();
        let mut add =
            |id: &'a str, name: &'a str, url: Option<&'a str>, position: Option<usize>| {
                let packages = catalog.packages_for(id, url);
                if !repositories::search_matches(id, url, name, &query)
                    && !packages.is_some_and(|pkgs| {
                        pkgs.iter().any(|pkg| {
                            pkg.name.to_lowercase().contains(&query)
                                || pkg
                                    .display_name
                                    .as_ref()
                                    .is_some_and(|name| name.to_lowercase().contains(&query))
                        })
                    })
                {
                    return;
                }
                let visible = !info.hidden_user_repositories.iter().any(|s| s == id);
                let category = if visible {
                    Filter::Visible
                } else {
                    Filter::Hidden
                };
                groups.counts[0] += 1;
                groups.counts[category as usize] += 1;
                if filter != Filter::All && category != filter {
                    return;
                }
                let group = if position.is_none() {
                    &mut groups.builtin
                } else {
                    &mut groups.custom
                };
                group.push(Source {
                    id,
                    name,
                    url,
                    position,
                    visible,
                    packages,
                    headers: catalog
                        .headers
                        .get(id)
                        .map(Vec::as_slice)
                        .unwrap_or_default(),
                });
            };
        for repo in repositories::builtin_repositories(
            info.use_official_repository,
            info.use_curated_repository,
        ) {
            let name = if repo.repo_id == repositories::OFFICIAL_REPO_ID {
                "VRChat Official"
            } else {
                "VRChat Curated"
            };
            add(repo.repo_id, name, Some(repo.url), None);
        }
        for (index, repo) in info.user_repositories.iter().enumerate() {
            add(
                &repo.id,
                &repo.display_name,
                repo.url.as_deref(),
                Some(index),
            );
        }
        groups
    }

    pub fn find(&self, id: &str) -> Option<Source<'a>> {
        self.builtin
            .iter()
            .chain(&self.custom)
            .find(|r| r.id == id)
            .copied()
    }
}

impl PackagesScreen {
    pub(crate) fn groups(&self) -> Groups<'_> {
        let Some(info) = self.repos.data() else {
            return Groups::default();
        };
        Groups::new(
            info,
            &self.sources.catalog,
            &self.search,
            self.sources.filter,
        )
    }

    pub(crate) fn refresh_sources(&mut self) {
        if self.repository_busy()
            || self.catalog_loading()
            || self.dialog.is_some()
            || self.sources.export
        {
            return;
        }
        self.load_repositories();
        self.load_catalog(true);
    }

    fn load_catalog(&mut self, force: bool) {
        self.sources.loaded = true;
        self.sources.catalog_task = Some(self.spawn_op(Catalog::load(self.env.clone(), force)));
    }

    pub(crate) fn catalog_loading(&self) -> bool {
        self.sources.catalog_task.is_some()
    }

    pub(crate) fn repository_busy(&self) -> bool {
        self.visibility.is_some()
            || self.reorder.is_some()
            || self.remove_repo.is_some()
            || self.add_confirm.is_some()
            || self.import_add.is_some()
            || self.export_repos.is_some()
            || self.repos_load.is_some()
    }

    pub(crate) fn prepare_grips(&mut self, cx: &mut gpui::App) {
        let Some(info) = self.repos.data() else {
            return;
        };
        let ids = info
            .user_repositories
            .iter()
            .map(|r| r.id.as_str())
            .collect::<HashSet<_>>();
        self.sources
            .handles
            .retain(|id, _| ids.contains(id.as_str()));
        for id in ids {
            if !self.sources.handles.contains_key(id) {
                self.sources
                    .handles
                    .insert(id.to_owned(), cx.focus_handle().tab_stop(true));
            }
        }
    }

    /// Consume the result of reading the local package collection. The caller
    /// drains settings and operation results before rendering this workspace.
    pub(crate) fn poll_sources(&mut self) -> bool {
        self.sources.native = true;
        if !self.sources.loaded && self.repos_load.is_none() && self.repos.data().is_some() {
            self.load_catalog(false);
        }
        match poll_slot(&mut self.sources.reading) {
            Drained::Finished(Ok(files)) => {
                self.enter_list(files.list);
                self.sources.origin = Some(files.origin);
                self.sources.error = files.error;
            }
            Drained::Finished(Err(error)) => self.push_effect(PackagesEffect::Thrown(error)),
            _ => {}
        }
        match poll_slot(&mut self.sources.catalog_task) {
            Drained::Finished(Ok(catalog)) => self.sources.catalog = catalog,
            Drained::Finished(Err(error)) => self.push_effect(PackagesEffect::Thrown(error)),
            _ => {}
        }
        self.repository_busy()
            || self.reading_list()
            || self.catalog_loading()
            || self.add_download.is_some()
            || self.import_download.is_some()
            || !self.pending_effects.is_empty()
    }

    pub(crate) fn move_source(&mut self, id: &str, target: &str) {
        if self.repository_busy() || id == target {
            return;
        }
        let groups = self.groups();
        let from = groups.find(id).and_then(|r| r.position);
        let to = groups.find(target).and_then(|r| r.position);
        if let (Some(from), Some(to)) = (from, to) {
            self.reorder(from, to);
        }
    }

    pub(crate) fn move_relative(&mut self, id: &str, down: bool) {
        let group = self.groups();
        let Some(index) = group.custom.iter().position(|r| r.id == id) else {
            return;
        };
        let to = if down {
            index + 1
        } else {
            index.saturating_sub(1)
        };
        if let Some(target) = group.custom.get(to) {
            let target = target.id.to_owned();
            self.move_source(id, &target);
        }
    }

    pub(crate) fn export_preview(&self) -> String {
        let Some(info) = self.repos.data() else {
            return String::new();
        };
        info.user_repositories
            .iter()
            .filter_map(|r| {
                let url = r.url.as_deref()?;
                Some(redact(
                    url,
                    self.sources
                        .catalog
                        .headers
                        .get(&r.id)
                        .map(Vec::as_slice)
                        .unwrap_or_default(),
                ))
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub(crate) fn clear_review(&mut self) {
        self.sources.menu = None;
        self.sources.export = false;
        self.sources.include_headers = false;
        self.sources.dialog_focus = None;
        self.sources.import_focus = None;
        self.sources.excluded.clear();
        self.sources.lines.clear();
        self.sources.invalid.clear();
        if let Some(slot) = self.sources.reading.take() {
            slot.token.cancel();
        }
        self.sources.origin = None;
        self.sources.list.clear();
        self.sources.error = None;
        self.pending_url_focus = false;
        self.header_fhs.clear();
        self.url_fh = None;
        self.add_download_ctx = None;
    }
}

/// Match VPM's .alcomrepositories format, replacing each value *before* URL
/// encoding. Header values are not passed to the preview or clipboard.
fn redact(url: &str, names: &[String]) -> String {
    if names.is_empty() {
        return url.to_owned();
    }
    let mut link = Url::parse("vcc://vpm/addRepo").unwrap();
    let mut params = link.query_pairs_mut();
    params.append_pair("url", url);
    for name in names {
        params.append_pair("headers[]", &format!("{name}:REDACTED"));
    }
    drop(params);
    link.to_string()
}
pub(crate) fn descriptor(
    lang: crate::i18n::Language,
    input: &str,
    extra: &[HeaderRow],
) -> Result<TauriRepositoryDescriptor, &'static str> {
    let bad_url = lang.ui("repositories.enter_http_https_url_vcc_link");
    if input.trim().lines().count() != 1 {
        return Err(bad_url);
    }
    let link = Url::parse(input.trim()).map_err(|_| bad_url)?;
    let (mut url, mut rows) = if matches!(link.scheme(), "http" | "https") {
        (link, Vec::new())
    } else {
        let info = alcom_core::deep_link::parse_add_repository_link(&link).ok_or(bad_url)?;
        // The shared parser collects into a map. Reject repeated fields
        // before a duplicated header can silently overwrite its first value.
        if link
            .query_pairs()
            .filter(|(key, _)| key == "headers[]")
            .count()
            != info.headers().len()
        {
            return Err(lang.ui("repositories.header_names_must_be_unique"));
        }
        let rows = info
            .headers()
            .iter()
            .map(|(name, value)| HeaderRow {
                name: name.clone(),
                value: value.clone(),
            })
            .collect();
        (info.url().clone(), rows)
    };
    if !url.username().is_empty() || url.password().is_some() {
        return Err(bad_url);
    }
    url.set_fragment(None);
    rows.extend_from_slice(extra);
    let validation = repositories::validate_headers(&rows);
    if validation.invalid_names {
        return Err(lang.ui("repositories.use_valid_header_name_without_spaces"));
    }
    if validation.invalid_values
        || rows.iter().any(|r| {
            r.value
                .chars()
                .any(|ch| ch.is_ascii_control() && ch != '\t')
        })
    {
        return Err(lang.ui("repositories.header_values_cannot_contain_control_characters"));
    }
    let mut names = HashSet::new();
    for row in &rows {
        let name = row.name.trim();
        if !name.is_empty() && !names.insert(name.to_ascii_lowercase()) {
            return Err(lang.ui("repositories.header_names_must_be_unique"));
        }
    }
    Ok(TauriRepositoryDescriptor {
        url,
        headers: repositories::headers_map(&rows),
    })
}

/// Never paint pasted link credentials, including partially typed links.
pub(crate) fn masked_input(lang: crate::i18n::Language, text: &str) -> String {
    text.lines()
        .map(|line| {
            if line
                .trim_start()
                .split_once(':')
                .is_some_and(|(scheme, _)| {
                    scheme.eq_ignore_ascii_case("vcc") || scheme.eq_ignore_ascii_case("alcom")
                })
            {
                descriptor(lang, line, &[])
                    .map(|d| {
                        if d.headers.is_empty() {
                            d.url.to_string()
                        } else {
                            lang.message(
                                "repositories.hidden_headers",
                                crate::i18n::Values::new().var("url", d.url.to_string()),
                            )
                        }
                    })
                    .unwrap_or_else(|_| lang.ui("repositories.invalid_repository_link").into())
            } else {
                line.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

impl PackagesScreen {
    pub(crate) fn open_incoming_repository(
        &mut self,
        repo: TauriRepositoryDescriptor,
        scheme: &str,
    ) {
        self.clear_review();
        self.enter_source(repo.url.into(), repo.headers);
        self.sources.origin = Some(
            if scheme == "vcc" {
                self.env
                    .language()
                    .ui("repositories.opened_from_a_vcc_link")
            } else {
                self.env
                    .language()
                    .ui("repositories.opened_from_an_alcom_link")
            }
            .into(),
        );
    }

    pub(crate) fn review_repository(&mut self) {
        let Some(PackagesDialog::AddRepository(AddRepositoryDialog::Entering {
            url, rows, ..
        })) = &self.dialog
        else {
            return;
        };
        let Ok(repo) = descriptor(self.env.language(), url, rows) else {
            return;
        };
        self.enter_source(repo.url.to_string(), repo.headers);
        self.sources.error = None;
        self.pending_url_focus = false;
        self.confirm_add();
    }

    fn enter_source(&mut self, url: String, headers: IndexMap<Box<str>, Box<str>>) {
        let mut rows = headers
            .into_iter()
            .map(|(name, value)| HeaderRow {
                name: name.into(),
                value: value.into(),
            })
            .collect::<Vec<_>>();
        let headers_open = !rows.is_empty();
        if !headers_open {
            rows.push(HeaderRow::default());
        }
        self.dialog = Some(PackagesDialog::AddRepository(
            AddRepositoryDialog::Entering {
                url,
                headers_open,
                rows,
            },
        ));
        self.pending_url_focus = true;
        self.header_fhs.clear();
    }

    pub(crate) fn edit_repository(&mut self) {
        if let Some(PackagesDialog::AddRepository(AddRepositoryDialog::Confirming {
            url,
            headers,
            ..
        })) = self.dialog.take()
        {
            self.enter_source(url, headers);
        } else if let Some((url, headers)) = self.add_download_ctx.take() {
            self.enter_source(url, headers);
        } else {
            self.open_add_dialog();
        }
    }

    pub(crate) fn read_repository_files(&mut self, paths: Vec<PathBuf>) {
        self.clear_review();
        self.enter_list(String::new());
        let lang = self.env.language();
        self.sources.reading =
            Some(self.spawn_op(async move { Ok(RepositoryFiles::read(paths, lang).await) }));
    }

    pub(crate) fn reading_list(&self) -> bool {
        self.sources.reading.is_some()
    }

    pub(crate) fn enter_list(&mut self, list: String) {
        self.sources.origin = None;
        self.sources.list = list;
        self.sources.excluded.clear();
        self.sources.error = None;
        self.show_import_list();
    }

    pub(super) fn retry_import(&mut self) {
        if self.sources.native {
            // The text and its indices are unchanged, so keep unchecked rows.
            self.sources.error = Some(self.env.language().ui("repositories.import_failed").into());
            self.show_import_list();
        } else {
            self.dialog = None;
            self.clear_review();
        }
    }

    fn show_import_list(&mut self) {
        self.dialog = Some(PackagesDialog::Import(ImportDialog::ConfirmingList {
            parsed: TauriParsedRepositories {
                repositories: Vec::new(),
                unparsable_lines: Vec::new(),
            },
        }));
        self.sources.import_focus = None;
    }

    pub(crate) fn review_list(&mut self) {
        if self.reading_list() {
            return;
        }
        let Some(PackagesDialog::Import(ImportDialog::ConfirmingList { parsed })) =
            self.dialog.as_mut()
        else {
            return;
        };
        parsed.repositories.clear();
        self.sources.lines.clear();
        self.sources.invalid.clear();
        let lang = self.env.language();
        for (idx, line) in self.sources.list.lines().enumerate() {
            let line = line.split('#').next().unwrap_or_default().trim();
            if line.is_empty() {
                continue;
            }
            match descriptor(lang, line, &[]) {
                Ok(repo) => {
                    parsed.repositories.push(repo);
                    self.sources.lines.push(idx + 1);
                }
                Err(_) => self.sources.invalid.push(idx + 1),
            }
        }
        if parsed.repositories.is_empty() {
            if self.sources.invalid.is_empty() {
                self.sources.error = Some(
                    lang.ui("repositories.enter_at_least_one_repository_url")
                        .into(),
                );
            } else {
                self.dialog = Some(PackagesDialog::Import(ImportDialog::ConfirmingPackages {
                    pairs: vec![],
                    open: None,
                }));
            }
        } else {
            self.confirm_import_list();
        }
    }

    pub(crate) fn after_source_added(&mut self) {
        self.clear_review();
        self.sources.filter = Filter::All;
        self.sources.expanded = self.sources.adding.take();
        if self.tab == PackagesTab::Repositories && self.sources.native {
            self.search.clear();
            self.sources.reveal = Some(gpui::ScrollAnchor::for_handle(self.sources.scroll.clone()));
        }
        self.sources.scroll.set_offset(Default::default());
        self.reload_tab(PackagesTab::Repositories);
    }

    pub(crate) fn request_export(&mut self) {
        if self.sources.include_headers {
            self.start_export_repositories();
        } else {
            self.push_effect(PackagesEffect::Pick(PickKind::SavePreview(
                self.export_preview(),
            )));
        }
    }
}
#[cfg(test)]
impl PackagesScreen {
    pub(crate) fn seed_sources(&mut self, info: TauriRepositoriesInfo, catalog: Catalog) {
        self.repos_load = None;
        self.repos = TabLoad::Loaded(info);
        self.sources.catalog = catalog;
        self.sources.loaded = true;
    }
}
