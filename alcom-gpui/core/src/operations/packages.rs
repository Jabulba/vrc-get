/*
 * Copyright (c) 2023 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! Operations over the package collection and the repository settings.
//!
//! These functions take the state caches and the environment io as plain
//! arguments; the Tauri commands in `vrc-get-gui` are thin adapters over
//! them. File pickers stay in the GUI: operations here receive the picked
//! paths and report UI-neutral outcomes.

use crate::dto::{TauriBasePackageInfo, TauriPackage};
use crate::error::RustError;
use crate::state::{GuiConfigState, PackageUpdateListener, PackagesState, SettingsState};
use futures::future::try_join_all;
use indexmap::IndexMap;
use log::info;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use tokio::fs::write;
use url::Url;
use vrc_get_vpm::environment::{
    AddUserPackageResult, Settings, UserPackageCollection, add_remote_repo,
    clear_package_cache as vpm_clear_package_cache,
};
use vrc_get_vpm::io::{DefaultEnvironmentIo, IoTrait};
use vrc_get_vpm::repositories_file::{RepositoriesFile, RepositoriesFileParseResult};
use vrc_get_vpm::repository::RemoteRepository;
use vrc_get_vpm::{HttpClient, UserRepoSetting, VersionSelector};

/// Refetches the package cache unconditionally.
pub async fn refetch_packages(
    packages: &PackagesState,
    config: &GuiConfigState,
    settings: &SettingsState,
    io: &DefaultEnvironmentIo,
    http: &reqwest::Client,
) -> Result<(), RustError> {
    packages.load_force(settings, io, http, config).await?;

    Ok(())
}

/// Loads the package collection, notifying `listener` about background
/// cache updates, and returns the packages for the UIs.
pub async fn get_packages(
    packages: &PackagesState,
    config: &GuiConfigState,
    settings: &SettingsState,
    io: &DefaultEnvironmentIo,
    http: &reqwest::Client,
    listener: Arc<dyn PackageUpdateListener>,
) -> Result<Vec<TauriPackage>, RustError> {
    let packages = packages
        .load_with_listener(settings, io, http, config, listener)
        .await?;

    Ok(packages
        .packages()
        .map(|value| TauriPackage::new(value))
        .collect::<Vec<_>>())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TauriUserRepository {
    pub index: usize,
    pub id: String,
    pub url: Option<String>,
    pub display_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TauriRepositoriesInfo {
    pub user_repositories: Vec<TauriUserRepository>,
    pub hidden_user_repositories: Vec<String>,
    pub hide_local_user_packages: bool,
    pub show_prerelease_packages: bool,
    pub use_official_repository: bool,
    pub use_curated_repository: bool,
}

/// Returns the information about the user repositories and the related
/// settings for the UIs.
pub async fn get_repositories_info(
    settings: &SettingsState,
    config: &GuiConfigState,
    io: &DefaultEnvironmentIo,
) -> Result<TauriRepositoriesInfo, RustError> {
    let config = config.get();
    let hidden_user_repositories = config.gui_hidden_repositories.iter().cloned().collect();
    let hide_local_user_packages = config.hide_local_user_packages;
    drop(config);

    let settings = settings.load(io).await?;
    let use_official_repository = !settings.ignore_official_repository();
    let use_curated_repository = !settings.ignore_curated_repository();
    let user_repositories = settings
        .get_user_repos()
        .iter()
        .enumerate()
        .filter(|(_, repo)| repo.id().is_some() || repo.url().is_some())
        .map(|(index, x)| {
            let id = x.id().or(x.url().map(Url::as_str)).unwrap();
            TauriUserRepository {
                index,
                id: id.to_string(),
                url: x.url().map(|x| x.to_string()),
                display_name: x.name().unwrap_or(id).to_string(),
            }
        })
        .collect();
    let show_prerelease_packages = settings.show_prerelease_packages();

    Ok(TauriRepositoriesInfo {
        user_repositories,
        hidden_user_repositories,
        hide_local_user_packages,
        show_prerelease_packages,
        use_official_repository,
        use_curated_repository,
    })
}

/// Hides the repository from the package list until it is shown again.
pub async fn hide_repository(config: &GuiConfigState, repository: String) -> Result<(), RustError> {
    let mut config = config.load_mut().await?;
    config.gui_hidden_repositories.insert(repository);
    config.save().await?;
    Ok(())
}

/// Shows the previously hidden repository again.
///
/// Hidden repositories may not be fetched, so the package cache is cleared
/// to fetch them again.
pub async fn show_repository(
    config: &GuiConfigState,
    packages: &PackagesState,
    repository: String,
) -> Result<(), RustError> {
    let mut config = config.load_mut().await?;
    config.gui_hidden_repositories.shift_remove(&repository);
    config.save().await?;
    // hidden repositories may not be fetched, so we need to fetch them again
    packages.clear_cache();
    Ok(())
}

/// Sets whether local user packages are hidden from the package list.
pub async fn set_hide_local_user_packages(
    config: &GuiConfigState,
    value: bool,
) -> Result<(), RustError> {
    let mut config = config.load_mut().await?;
    config.hide_local_user_packages = value;
    config.save().await?;
    Ok(())
}

#[derive(Debug, Serialize, Clone)]
pub struct TauriRemoteRepositoryInfo {
    pub display_name: String,
    pub id: String,
    pub url: String,
    pub packages: Vec<TauriBasePackageInfo>,
}

#[derive(Debug, Serialize, Clone)]
#[serde(tag = "type")]
pub enum TauriDownloadRepository {
    BadUrl,
    Duplicated {
        reason: TauriDuplicatedReason,
        // "com.vrchat.repos.official" or "com.vrchat.repos.curated" means such repository
        duplicated_name: String,
    },
    DownloadError {
        message: String,
    },
    Success {
        value: TauriRemoteRepositoryInfo,
    },
}

#[derive(Debug, Serialize, Clone, PartialEq, Eq)]
pub enum TauriDuplicatedReason {
    URLDuplicated,
    IDDuplicated,
}

/// Downloads the repository at `url` and reports whether it can be added.
pub async fn download_repository(
    settings: &SettingsState,
    io: &DefaultEnvironmentIo,
    http: &reqwest::Client,
    url: String,
    headers: IndexMap<Box<str>, Box<str>>,
) -> Result<TauriDownloadRepository, RustError> {
    let url: Url = match url.parse() {
        Err(_) => {
            return Ok(TauriDownloadRepository::BadUrl);
        }
        Ok(url) => url,
    };

    {
        let settings = settings.load(io).await?;
        let user_repo_urls = user_repo_urls(&settings);
        let user_repo_ids = user_repo_ids(&settings);

        download_one_repository(http, &url, &headers, &user_repo_urls, &user_repo_ids).await
    }
}

fn user_repo_urls(settings: &Settings) -> HashMap<String, String> {
    let mut user_repo_urls = settings
        .get_user_repos()
        .iter()
        .flat_map(|x| {
            x.url().map(|u| {
                (
                    u.to_string(),
                    x.name().or(x.id()).unwrap_or(u.as_str()).to_string(),
                )
            })
        })
        .collect::<HashMap<String, String>>();

    if !settings.ignore_curated_repository() {
        // should we check more urls?
        user_repo_urls.insert(
            "https://packages.vrchat.com/curated?download".to_owned(),
            "com.vrchat.repos.official".to_string(),
        );
    }

    if !settings.ignore_official_repository() {
        user_repo_urls.insert(
            "https://packages.vrchat.com/official?download".to_owned(),
            "com.vrchat.repos.curated".to_string(),
        );
    }

    user_repo_urls
}

fn user_repo_ids(settings: &Settings) -> HashMap<String, String> {
    let mut user_repo_ids = settings
        .get_user_repos()
        .iter()
        .flat_map(|x| {
            x.id()
                .map(|i| (i.to_string(), x.name().unwrap_or(i).to_string()))
        })
        .collect::<HashMap<String, String>>();

    if !settings.ignore_curated_repository() {
        user_repo_ids.insert(
            "com.vrchat.repos.curated".to_owned(),
            "com.vrchat.repos.curated".to_string(),
        );
    }

    if !settings.ignore_official_repository() {
        user_repo_ids.insert(
            "com.vrchat.repos.official".to_owned(),
            "com.vrchat.repos.official".to_string(),
        );
    }

    user_repo_ids
}

async fn download_one_repository(
    client: &impl HttpClient,
    repository_url: &Url,
    headers: &IndexMap<Box<str>, Box<str>>,
    user_repo_urls: &HashMap<String, String>,
    user_repo_ids: &HashMap<String, String>,
) -> Result<TauriDownloadRepository, RustError> {
    if let Some(name) = user_repo_urls.get(repository_url.as_str()) {
        return Ok(TauriDownloadRepository::Duplicated {
            reason: TauriDuplicatedReason::URLDuplicated,
            duplicated_name: name.to_string(),
        });
    }

    let repo = match RemoteRepository::download(client, repository_url, headers).await {
        Ok((repo, _)) => repo,
        Err(e) => {
            return Ok(TauriDownloadRepository::DownloadError {
                message: e.to_string(),
            });
        }
    };

    let url = repo.url().unwrap_or(repository_url).as_str();
    let id = repo.id().unwrap_or(url);

    if let Some(name) = user_repo_ids.get(id) {
        return Ok(TauriDownloadRepository::Duplicated {
            reason: TauriDuplicatedReason::IDDuplicated,
            duplicated_name: name.to_string(),
        });
    }

    Ok(TauriDownloadRepository::Success {
        value: TauriRemoteRepositoryInfo {
            id: id.to_string(),
            url: url.to_string(),
            display_name: repo.name().unwrap_or(id).to_string(),
            packages: repo
                .get_packages()
                .filter_map(|x| x.get_latest(VersionSelector::latest_for(None, true)))
                .filter(|x| !x.is_yanked())
                .map(TauriBasePackageInfo::new)
                .collect(),
        },
    })
}

#[derive(Debug, Serialize)]
pub enum TauriAddRepositoryResult {
    BadUrl,
    Success,
}

/// Adds the remote repository at `url` to the user repositories.
pub async fn add_repository(
    settings: &SettingsState,
    packages: &PackagesState,
    io: &DefaultEnvironmentIo,
    http: &reqwest::Client,
    url: String,
    headers: IndexMap<Box<str>, Box<str>>,
) -> Result<TauriAddRepositoryResult, RustError> {
    let url: Url = match url.parse() {
        Err(_) => {
            return Ok(TauriAddRepositoryResult::BadUrl);
        }
        Ok(url) => url,
    };

    let mut settings = settings.load_mut(io).await?;
    add_remote_repo(&mut settings, url, None, headers, io, http).await?;
    settings.save().await?;

    // force update repository
    packages.clear_cache();

    Ok(TauriAddRepositoryResult::Success)
}

// Verifies that the repo at `index` in the freshly-loaded settings still has
// the `expected_id` the frontend last saw. Guards against silent corruption
// from external writes to settings.json between fetch and mutation.
fn verify_repo_at_index(
    repos: &[UserRepoSetting],
    index: usize,
    expected_id: &str,
) -> Result<(), RustError> {
    let Some(repo) = repos.get(index) else {
        return Err(RustError::unrecoverable_str(format!(
            "Repository index {index} out of range (expected id {expected_id}). \
             settings.json was likely modified externally; please refresh."
        )));
    };
    let actual = repo.id().or(repo.url().map(Url::as_str));
    if actual != Some(expected_id) {
        return Err(RustError::unrecoverable_str(format!(
            "Repository at index {index} changed (expected id {expected_id}, found {actual:?}). \
             settings.json was likely modified externally; please refresh."
        )));
    }
    Ok(())
}

/// Removes the user repository at `index`, verifying that it still has the
/// `expected_id` the frontend last saw.
pub async fn remove_repository(
    settings: &SettingsState,
    packages: &PackagesState,
    io: &DefaultEnvironmentIo,
    index: usize,
    expected_id: String,
) -> Result<(), RustError> {
    let mut settings = settings.load_mut(io).await?;

    verify_repo_at_index(settings.get_user_repos(), index, &expected_id)?;

    let removed = settings.remove_repo_at_index(index);

    settings.save().await?;

    if let Some(repo) = &removed {
        io.remove_file(repo.local_path()).await.ok();
    }

    packages.clear_cache();

    Ok(())
}

#[derive(Debug, Serialize, Clone)]
pub struct TauriParsedRepositories {
    pub repositories: Vec<TauriRepositoryDescriptor>,
    pub unparsable_lines: Vec<String>,
}

impl From<RepositoriesFileParseResult> for TauriParsedRepositories {
    fn from(result: RepositoriesFileParseResult) -> Self {
        Self {
            repositories: result
                .parsed()
                .repositories()
                .iter()
                .map(|x| TauriRepositoryDescriptor {
                    url: x.url().clone(),
                    headers: x.headers().clone(),
                })
                .collect(),
            unparsable_lines: result.unparseable_lines().to_vec(),
        }
    }
}

type Headers = IndexMap<Box<str>, Box<str>>;

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct TauriRepositoryDescriptor {
    pub url: Url,
    pub headers: Headers,
}

#[derive(Debug, Deserialize)]
pub struct TauriUserRepositoryRef {
    pub index: usize,
    pub id: String,
}

/// Reorders the user repositories according to `repos`, verifying that every
/// repository still has the id the frontend last saw.
pub async fn reorder_repositories(
    settings: &SettingsState,
    packages: &PackagesState,
    io: &DefaultEnvironmentIo,
    repos: Vec<TauriUserRepositoryRef>,
) -> Result<(), RustError> {
    let mut settings = settings.load_mut(io).await?;
    log::debug!("reorder user repositories: {} entries", repos.len());

    let user_repos = settings.get_user_repos();
    for r in &repos {
        verify_repo_at_index(user_repos, r.index, &r.id)?;
    }

    let indices: Vec<usize> = repos.into_iter().map(|r| r.index).collect();
    settings.reorder_user_repos_by_indices(&indices);
    settings.save().await?;
    packages.clear_cache();
    Ok(())
}

/// Parses the content of an ALCOM repositories file.
///
/// The file picker that produces the content stays in the GUIs.
pub fn parse_repositories_file(repositories_file: &str) -> TauriParsedRepositories {
    RepositoriesFile::parse(repositories_file).into()
}

/// Downloads the given repositories concurrently, calling `on_progress` with
/// the number of finished downloads.
///
/// Repositories duplicated within the given list are marked as duplicated
/// after all downloads finish, like the vrc-get cli does.
pub async fn import_download_repositories(
    settings: &SettingsState,
    io: &DefaultEnvironmentIo,
    http: &reqwest::Client,
    repositories: Vec<TauriRepositoryDescriptor>,
    on_progress: impl Fn(usize) + Clone + Send,
) -> Result<Vec<(TauriRepositoryDescriptor, TauriDownloadRepository)>, RustError> {
    let settings = settings.load(io).await?;
    {
        let user_repo_urls = user_repo_urls(&settings);
        let mut user_repo_ids = user_repo_ids(&settings);
        drop(settings);

        info!("downloading {} repositories", repositories.len());

        let counter = AtomicUsize::new(0);

        let counter_ref = &counter;
        let user_repo_urls_ref = &user_repo_urls;
        let user_repo_ids_ref = &user_repo_ids;

        let mut results = try_join_all(repositories.into_iter().map(|adding_repo| {
            let on_progress = on_progress.clone();
            async move {
                let downloaded = download_one_repository(
                    http,
                    &adding_repo.url,
                    &adding_repo.headers,
                    user_repo_urls_ref,
                    user_repo_ids_ref,
                )
                .await?;

                info!("downloaded repository: {:?}", adding_repo.url);

                let count = counter_ref.fetch_add(1, Ordering::Relaxed);
                on_progress(count);

                Ok::<_, RustError>((adding_repo, downloaded))
            }
        }))
        .await?;

        for (_, downloaded) in results.as_mut_slice() {
            if let TauriDownloadRepository::Success { value } = &downloaded {
                if let Some(name) = user_repo_ids.get(&value.id) {
                    info!("duplicated repository in list: {}", value.url);
                    *downloaded = TauriDownloadRepository::Duplicated {
                        reason: TauriDuplicatedReason::IDDuplicated,
                        duplicated_name: name.to_string(),
                    };
                } else {
                    user_repo_ids.insert(value.id.to_string(), value.display_name.clone());
                }
            }
        }

        Ok(results)
    }
}

/// Adds the given repositories to the user repositories.
pub async fn import_add_repositories(
    settings: &SettingsState,
    packages: &PackagesState,
    http: &reqwest::Client,
    io: &DefaultEnvironmentIo,
    repositories: Vec<TauriRepositoryDescriptor>,
) -> Result<(), RustError> {
    let mut settings = settings.load_mut(io).await?;
    for adding_repo in repositories {
        add_remote_repo(
            &mut settings,
            adding_repo.url,
            None,
            adding_repo.headers,
            io,
            http,
        )
        .await?;
    }
    settings.save().await?;

    // force update repository
    packages.clear_cache();

    Ok(())
}

/// Exports the user repositories to the file at `path`.
///
/// The file picker that chooses `path` stays in the GUIs.
pub async fn export_repositories(
    settings: &SettingsState,
    io: &DefaultEnvironmentIo,
    path: &Path,
) -> Result<(), RustError> {
    let repositories = settings.load(io).await?.export_repositories();

    write(path, repositories).await?;

    Ok(())
}

/// Clears the downloaded package cache and the in-memory package collection.
pub async fn clear_package_cache(
    packages: &PackagesState,
    io: &DefaultEnvironmentIo,
) -> Result<(), RustError> {
    vpm_clear_package_cache(io).await?;
    packages.clear_cache();

    Ok(())
}

#[derive(Debug, Serialize, Deserialize)]
pub struct TauriUserPackage {
    pub path: String,
    pub package: TauriBasePackageInfo,
}

impl TauriUserPackage {
    /// Find the exact local source from a folder selection. Repository packages
    /// and other folders can have the same ID and version.
    pub fn find_in<'a>(
        &self,
        collection: &'a vrc_get_vpm::environment::PackageCollection,
    ) -> Option<vrc_get_vpm::PackageInfo<'a>> {
        collection
            .user_packages()
            .iter()
            .find(|(path, manifest)| {
                path == Path::new(&self.path)
                    && manifest.name() == self.package.name
                    && crate::dto::TauriVersion::from(manifest.version()) == self.package.version
            })
            .map(|(path, manifest)| vrc_get_vpm::PackageInfo::local(manifest, path))
    }
}

/// Returns the local user packages registered in the settings.
pub async fn get_user_packages(
    settings: &SettingsState,
    io: &DefaultEnvironmentIo,
) -> Result<Vec<TauriUserPackage>, RustError> {
    let settings = settings.load(io).await?;
    let packages = UserPackageCollection::load(&settings, io).await;

    Ok(packages
        .packages()
        .filter_map(|(path, json)| {
            let path = path.as_os_str().to_str()?;
            Some(TauriUserPackage {
                path: path.into(),
                package: TauriBasePackageInfo::new(json),
            })
        })
        .collect())
}

/// The outcome of adding user package folders, without the picker states.
///
/// The GUIs map this to their picker result enums; `NoFolderSelected` and the
/// path conversion failures are handled by the picker itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddUserPackagesOutcome {
    InvalidSelection,
    AlreadyAdded,
    Successful,
}

/// Adds the given package folders as user packages.
///
/// The paths must be absolute; the folder picker that produces them stays
/// in the GUIs.
pub async fn add_user_packages(
    settings: &SettingsState,
    packages: &PackagesState,
    io: &DefaultEnvironmentIo,
    package_paths: Vec<String>,
) -> Result<AddUserPackagesOutcome, RustError> {
    {
        let mut settings = settings.load_mut(io).await?;
        for package_path in package_paths {
            match settings
                .add_user_package(Path::new(&package_path), io)
                .await
            {
                AddUserPackageResult::Success => {}
                AddUserPackageResult::NonAbsolute => unreachable!("absolute path"),
                AddUserPackageResult::BadPackage => {
                    return Ok(AddUserPackagesOutcome::InvalidSelection);
                }
                AddUserPackageResult::AlreadyAdded => {
                    return Ok(AddUserPackagesOutcome::AlreadyAdded);
                }
            }
        }

        settings.save().await?;
    }

    packages.clear_cache();

    Ok(AddUserPackagesOutcome::Successful)
}

/// Removes the user package folder at `path` from the settings.
pub async fn remove_user_packages(
    settings: &SettingsState,
    packages: &PackagesState,
    io: &DefaultEnvironmentIo,
    path: &str,
) -> Result<(), RustError> {
    {
        let mut settings = settings.load_mut(io).await?;
        settings.remove_user_package(Path::new(path));
        settings.save().await?;
    }

    packages.clear_cache();

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::operations::test_util::{path_str, temp_env};
    use std::path::PathBuf;

    /// Writes a settings.json with the given user repositories.
    async fn write_settings(dir: &std::path::Path, user_repos: serde_json::Value) {
        let settings = serde_json::json!({
            "userRepos": user_repos,
        });
        tokio::fs::write(
            dir.join("settings.json"),
            serde_json::to_vec(&settings).unwrap(),
        )
        .await
        .unwrap();
    }

    fn repo(local_path: &str, url: Option<&str>, name: Option<&str>) -> serde_json::Value {
        let mut repo = serde_json::Map::new();
        repo.insert("localPath".into(), local_path.into());
        if let Some(url) = url {
            repo.insert("url".into(), url.into());
        }
        if let Some(name) = name {
            repo.insert("name".into(), name.into());
        }
        serde_json::Value::Object(repo)
    }

    fn http_client() -> reqwest::Client {
        reqwest::Client::new()
    }

    #[tokio::test]
    async fn parses_repositories_file_with_comments_and_bad_lines() {
        let parsed = parse_repositories_file(
            "https://packages.vrchat.com/official\n\
             # a comment line\n\
             https://example.com/repo\n\
             not a url\n",
        );

        assert_eq!(parsed.repositories.len(), 2);
        assert_eq!(
            parsed.repositories[0].url.as_str(),
            "https://packages.vrchat.com/official"
        );
        assert_eq!(
            parsed.repositories[1].url.as_str(),
            "https://example.com/repo"
        );
        assert_eq!(parsed.unparsable_lines, vec!["not a url".to_string()]);
    }

    #[tokio::test]
    async fn download_repository_reports_bad_url_and_duplicated_url() {
        let (dir, io) = temp_env();
        write_settings(
            dir.path(),
            serde_json::json!([repo(
                "repo.json",
                Some("https://example.com/repo"),
                Some("Example Repo")
            )]),
        )
        .await;
        let settings = SettingsState::new();
        let http = http_client();

        let result = download_repository(
            &settings,
            &io,
            &http,
            "not a url".to_string(),
            IndexMap::new(),
        )
        .await
        .unwrap();
        assert!(matches!(result, TauriDownloadRepository::BadUrl));

        let result = download_repository(
            &settings,
            &io,
            &http,
            "https://example.com/repo".to_string(),
            IndexMap::new(),
        )
        .await
        .unwrap();
        match result {
            TauriDownloadRepository::Duplicated {
                reason,
                duplicated_name,
            } => {
                assert!(matches!(reason, TauriDuplicatedReason::URLDuplicated));
                assert_eq!(duplicated_name, "Example Repo");
            }
            _ => panic!("expected duplicated repository"),
        }
    }

    #[tokio::test]
    async fn repositories_info_lists_user_repos_and_state() {
        let (dir, io) = temp_env();
        write_settings(
            dir.path(),
            serde_json::json!([
                repo("a.json", Some("https://example.com/a"), Some("Repo A")),
                repo("b.json", None, None), // filtered out: no id and no url
            ]),
        )
        .await;
        let settings = SettingsState::new();
        let config = GuiConfigState::new_load(&io).await.unwrap();

        let info = get_repositories_info(&settings, &config, &io)
            .await
            .unwrap();

        assert_eq!(info.user_repositories.len(), 1);
        let repo = &info.user_repositories[0];
        assert_eq!(repo.index, 0);
        assert_eq!(repo.id, "https://example.com/a"); // id falls back to the url
        assert_eq!(repo.url.as_deref(), Some("https://example.com/a"));
        assert_eq!(repo.display_name, "Repo A");
        assert!(info.hidden_user_repositories.is_empty());
        assert!(!info.hide_local_user_packages);
        assert!(!info.show_prerelease_packages);
        assert!(info.use_official_repository);
        assert!(info.use_curated_repository);
    }

    #[tokio::test]
    async fn hide_and_show_repository_roundtrip() {
        let (_dir, io) = temp_env();
        let config = GuiConfigState::new_load(&io).await.unwrap();
        let packages = PackagesState::new();

        hide_repository(&config, "repo-id".to_string())
            .await
            .unwrap();
        assert!(config.get().gui_hidden_repositories.contains("repo-id"));

        show_repository(&config, &packages, "repo-id".to_string())
            .await
            .unwrap();
        assert!(!config.get().gui_hidden_repositories.contains("repo-id"));
    }

    #[tokio::test]
    async fn set_hide_local_user_packages_persists() {
        let (dir, io) = temp_env();
        let config = GuiConfigState::new_load(&io).await.unwrap();

        set_hide_local_user_packages(&config, true).await.unwrap();
        assert!(config.get().hide_local_user_packages);

        // the value must survive a reload
        let reloaded = GuiConfigState::new_load(&io).await.unwrap();
        assert!(reloaded.get().hide_local_user_packages);
        drop(reloaded);
        drop(config);

        // sanity: the config file was written under the environment root
        assert!(dir.path().join("vrc-get/gui-config.json").exists());
    }

    /// Creates a local user package folder with a package.json.
    async fn create_user_package(root: &std::path::Path, name: &str) -> PathBuf {
        let path = root.join(name);
        tokio::fs::create_dir_all(&path).await.unwrap();
        tokio::fs::write(
            path.join("package.json"),
            format!(
                r#"{{"name": "{name}", "version": "1.0.0", "displayName": "{name}", "author": "test", "unity": "2022.3.6f1", "url": ""}}"#
            ),
        )
        .await
        .unwrap();
        path
    }

    #[tokio::test]
    async fn add_get_and_remove_user_packages_roundtrip() {
        let (dir, io) = temp_env();
        let settings = SettingsState::new();
        let packages = PackagesState::new();

        let pkg = create_user_package(dir.path(), "com.example.test").await;

        let outcome = add_user_packages(&settings, &packages, &io, vec![path_str(&pkg)])
            .await
            .unwrap();
        assert_eq!(outcome, AddUserPackagesOutcome::Successful);

        let user_packages = get_user_packages(&settings, &io).await.unwrap();
        assert_eq!(user_packages.len(), 1);
        assert_eq!(user_packages[0].path, path_str(&pkg));
        assert_eq!(user_packages[0].package.name, "com.example.test");

        // adding the same folder again reports AlreadyAdded
        let outcome = add_user_packages(&settings, &packages, &io, vec![path_str(&pkg)])
            .await
            .unwrap();
        assert_eq!(outcome, AddUserPackagesOutcome::AlreadyAdded);

        // a folder without a valid package.json is an invalid selection
        let bad = dir.path().join("not-a-package");
        tokio::fs::create_dir_all(&bad).await.unwrap();
        let outcome = add_user_packages(&settings, &packages, &io, vec![path_str(&bad)])
            .await
            .unwrap();
        assert_eq!(outcome, AddUserPackagesOutcome::InvalidSelection);

        // removing the package drops it from the settings
        remove_user_packages(&settings, &packages, &io, &path_str(&pkg))
            .await
            .unwrap();
        let user_packages = get_user_packages(&settings, &io).await.unwrap();
        assert!(user_packages.is_empty());
    }

    #[tokio::test]
    async fn removing_from_a_stale_list_cannot_restore_a_deleted_repository() {
        let (dir, io) = temp_env();
        write_settings(
            dir.path(),
            serde_json::json!([
                repo("a.json", Some("https://example.com/a"), None),
                repo("b.json", Some("https://example.com/b"), None),
            ]),
        )
        .await;
        let settings = SettingsState::new();
        let packages = PackagesState::new();
        let config = GuiConfigState::new_load(&io).await.unwrap();
        let list = get_repositories_info(&settings, &config, &io)
            .await
            .unwrap();
        let [a, b] = list.user_repositories.as_slice() else {
            panic!("expected two repositories")
        };

        remove_repository(&SettingsState::new(), &packages, &io, a.index, a.id.clone())
            .await
            .unwrap();
        let result = remove_repository(&settings, &packages, &io, b.index, b.id.clone()).await;

        let saved = get_repositories_info(&SettingsState::new(), &config, &io)
            .await
            .unwrap();
        assert_eq!(saved.user_repositories[0].id, b.id);
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn remove_repository_verifies_id_and_bounds() {
        let (dir, io) = temp_env();
        write_settings(
            dir.path(),
            serde_json::json!([repo("repo.json", Some("https://example.com/repo"), None)]),
        )
        .await;
        let settings = SettingsState::new();
        let packages = PackagesState::new();

        // wrong id: refused
        let err = remove_repository(&settings, &packages, &io, 0, "wrong-id".to_string())
            .await
            .unwrap_err();
        assert!(
            matches!(err, RustError::Unrecoverable { ref message } if message.contains("changed")),
            "unexpected error: {err:?}"
        );

        // out of range: refused
        let err = remove_repository(&settings, &packages, &io, 5, "x".to_string())
            .await
            .unwrap_err();
        assert!(
            matches!(err, RustError::Unrecoverable { ref message } if message.contains("out of range")),
            "unexpected error: {err:?}"
        );

        // correct id: removed; the id falls back to the url
        remove_repository(
            &settings,
            &packages,
            &io,
            0,
            "https://example.com/repo".to_string(),
        )
        .await
        .unwrap();

        let settings = settings.load(&io).await.unwrap();
        assert!(settings.get_user_repos().is_empty());
    }

    #[tokio::test]
    async fn reorder_repositories_verifies_ids() {
        let (dir, io) = temp_env();
        write_settings(
            dir.path(),
            serde_json::json!([
                repo("a.json", Some("https://example.com/a"), Some("A")),
                repo("b.json", Some("https://example.com/b"), Some("B")),
            ]),
        )
        .await;
        let settings = SettingsState::new();
        let packages = PackagesState::new();

        let err = reorder_repositories(
            &settings,
            &packages,
            &io,
            vec![
                TauriUserRepositoryRef {
                    index: 0,
                    id: "wrong".to_string(),
                },
                TauriUserRepositoryRef {
                    index: 1,
                    id: "https://example.com/b".to_string(),
                },
            ],
        )
        .await
        .unwrap_err();
        assert!(
            matches!(err, RustError::Unrecoverable { ref message } if message.contains("changed")),
            "unexpected error: {err:?}"
        );

        // swap the two repositories
        reorder_repositories(
            &settings,
            &packages,
            &io,
            vec![
                TauriUserRepositoryRef {
                    index: 1,
                    id: "https://example.com/b".to_string(),
                },
                TauriUserRepositoryRef {
                    index: 0,
                    id: "https://example.com/a".to_string(),
                },
            ],
        )
        .await
        .unwrap();

        let settings = settings.load(&io).await.unwrap();
        let urls: Vec<_> = settings
            .get_user_repos()
            .iter()
            .map(|x| x.url().unwrap().to_string())
            .collect();
        assert_eq!(
            urls,
            vec![
                "https://example.com/b".to_string(),
                "https://example.com/a".to_string()
            ]
        );
    }

    #[tokio::test]
    async fn export_repositories_writes_user_repo_urls() {
        let (dir, io) = temp_env();
        write_settings(
            dir.path(),
            serde_json::json!([repo(
                "a.json",
                Some("https://example.com/a"),
                Some("Repo A")
            )]),
        )
        .await;
        let settings = SettingsState::new();
        let out = dir.path().join("exported_repos.txt");

        export_repositories(&settings, &io, &out).await.unwrap();

        let contents = tokio::fs::read_to_string(&out).await.unwrap();
        assert!(
            contents.contains("https://example.com/a"),
            "exported repositories missing url: {contents:?}"
        );
    }

    #[tokio::test]
    async fn clear_package_cache_removes_vrc_get_cache_files() {
        let (dir, io) = temp_env();
        let packages = PackagesState::new();
        let pkg_cache = dir.path().join("Repos").join("com.example.pkg");
        tokio::fs::create_dir_all(&pkg_cache).await.unwrap();
        tokio::fs::write(pkg_cache.join("vrc-get-test.zip"), b"x")
            .await
            .unwrap();
        tokio::fs::write(pkg_cache.join("vrc-get-test.zip.sha256"), b"x")
            .await
            .unwrap();
        tokio::fs::write(pkg_cache.join("other.zip"), b"x")
            .await
            .unwrap();

        clear_package_cache(&packages, &io).await.unwrap();

        assert!(!pkg_cache.join("vrc-get-test.zip").exists());
        assert!(!pkg_cache.join("vrc-get-test.zip.sha256").exists());
        assert!(pkg_cache.join("other.zip").exists());
    }
}
