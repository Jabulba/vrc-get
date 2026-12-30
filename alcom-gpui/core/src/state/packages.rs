/*
 * Copyright (c) 2023 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

use crate::dto::TauriPackage;
use crate::state::{GuiConfigState, SettingsState};
use crate::utils::YokeExt;
use arc_swap::ArcSwapOption;
use indexmap::IndexSet;
use std::future::Future;
use std::io;
use std::marker::PhantomData;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;
use vrc_get_vpm::environment::PackageCollection;
use vrc_get_vpm::io::DefaultEnvironmentIo;
use vrc_get_vpm::repository::LocalCachedRepository;
use vrc_get_vpm::{PackageCollection as _, PackageInfo};
use yoke::{Yoke, Yokeable};

/// Notifies the GUI about background package-cache updates.
///
/// The Tauri GUI implements this by emitting the `package-update-in-progress`
/// and `package-update-background` events, and by writing the refetched
/// repository ids back to the settings.
pub trait PackageUpdateListener: Send + Sync + 'static {
    /// Called with `true` when the background refetch starts, `false` when it finishes.
    fn update_in_progress(&self, in_progress: bool);

    /// Called with the refetched package list when the background refetch finishes.
    fn background_updated(&self, packages: Vec<TauriPackage>);

    /// Writes the repository ids of the refetched `collection` back to the settings.
    fn persist_repository_ids<'a>(
        &'a self,
        io: &'a DefaultEnvironmentIo,
        collection: &'a PackageCollection,
    ) -> Pin<Box<dyn Future<Output = ()> + Send + 'a>>;
}

#[derive(Yokeable)]
struct YokeData<'env> {
    packages: Vec<PackageInfo<'env>>,
}

impl<'env> YokeData<'env> {
    pub fn new(packages: Vec<PackageInfo<'env>>) -> Self {
        Self { packages }
    }
}

type Data = Yoke<YokeData<'static>, Arc<PackageCollection>>;

struct PackagesStateInner {
    pub data: Data,
    pub crated_at: std::time::Instant,
}

impl PackagesStateInner {
    pub fn new(data: Data) -> Self {
        let crated_at = std::time::Instant::now();
        Self { data, crated_at }
    }

    pub fn is_new(&self) -> bool {
        self.crated_at.elapsed() < Duration::from_secs(60 * 5)
    }
}

pub struct PackagesState {
    inner: Arc<ArcSwapOption<PackagesStateInner>>,
    load_lock: tokio::sync::Mutex<()>,
}
impl Default for PackagesState {
    fn default() -> Self {
        Self::new()
    }
}

impl PackagesState {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(ArcSwapOption::new(None)),
            load_lock: tokio::sync::Mutex::new(()),
        }
    }

    pub async fn load_fully(
        &self,
        settings: &SettingsState,
        io: &DefaultEnvironmentIo,
        http: &reqwest::Client,
        config: &GuiConfigState,
    ) -> io::Result<PackagesStateRef<'_>> {
        let inner = self.inner.load_full();

        // If the data is new enough, we can use it.
        if let Some(inner) = inner.filter(|x| x.is_new()) {
            return Ok(PackagesStateRef {
                arc: inner,
                _phantom_data: PhantomData,
            });
        }

        self.load_impl(settings, io, http, config, None, false)
            .await
    }

    pub async fn load_with_listener(
        &self,
        settings: &SettingsState,
        io: &DefaultEnvironmentIo,
        http: &reqwest::Client,
        config: &GuiConfigState,
        listener: Arc<dyn PackageUpdateListener>,
    ) -> io::Result<PackagesStateRef<'_>> {
        let inner = self.inner.load_full();

        // If the data is new enough, we can use it.
        if let Some(inner) = inner.filter(|x| x.is_new()) {
            return Ok(PackagesStateRef {
                arc: inner,
                _phantom_data: PhantomData,
            });
        }

        self.load_impl(settings, io, http, config, Some(listener), false)
            .await
    }

    pub async fn load_force(
        &self,
        settings: &SettingsState,
        io: &DefaultEnvironmentIo,
        http: &reqwest::Client,
        config: &GuiConfigState,
    ) -> io::Result<PackagesStateRef<'_>> {
        self.load_impl(settings, io, http, config, None, true).await
    }

    async fn load_impl(
        &self,
        settings: &SettingsState,
        io: &DefaultEnvironmentIo,
        http: &reqwest::Client,
        config: &GuiConfigState,
        listener: Option<Arc<dyn PackageUpdateListener>>,
        force: bool,
    ) -> io::Result<PackagesStateRef<'_>> {
        // We won't allow multiple threads to load the data at the same time.
        let guard = self.load_lock.lock().await;

        if !force {
            // if it's not forced, we can check if the data is already loaded.
            let loaded = self.inner.load_full();
            if let Some(loaded) = loaded.filter(|x| x.is_new()) {
                // Another thread loaded it while we were waiting.
                return Ok(PackagesStateRef {
                    arc: loaded,
                    _phantom_data: PhantomData,
                });
            }
        }

        let settings_state = settings;
        let settings = settings_state.load(io).await?;

        // We don't fetch hidden repositories if they have cache, unless the user explicitly requested refetching (force).
        let hidden = config.get().gui_hidden_repositories.clone();
        let refetch_filter =
            move |repo: &LocalCachedRepository| force || !is_hidden_repository(&hidden, repo);

        let collection = if let Some(listener) = listener {
            let collection = PackageCollection::load_cache(&settings, io).await?;

            tokio::spawn({
                let mut collection = collection.clone();
                let inner_arc = Arc::clone(&self.inner);
                let io = io.clone();
                let http = http.clone();
                async move {
                    listener.update_in_progress(true);
                    tokio::time::sleep(Duration::from_millis(500)).await;
                    collection
                        .update_cache_with_refetch_filter(&io, &http, &refetch_filter)
                        .await;
                    listener.persist_repository_ids(&io, &collection).await;
                    let arc = Arc::new(PackagesStateInner::new(collect_packages(collection)));
                    inner_arc.store(Some(arc.clone()));
                    listener.update_in_progress(false);
                    listener.background_updated(
                        arc.data
                            .get()
                            .packages
                            .iter()
                            .map(TauriPackage::new)
                            .collect::<Vec<_>>(),
                    );
                }
            });

            collection
        } else {
            let collection = PackageCollection::load_with_refetch_filter(
                &settings,
                io,
                Some(http),
                &refetch_filter,
            )
            .await?;
            drop(settings); // release the settings so that update_repository_ids can reuse it
            update_repository_ids(settings_state, io, &collection).await;
            collection
        };

        fn collect_packages(
            collection: PackageCollection,
        ) -> Yoke<YokeData<'static>, Arc<PackageCollection>> {
            Yoke::<YokeData<'static>, _>::attach_to_cart(Arc::new(collection), |x| {
                YokeData::new(x.get_all_packages().collect())
            })
        }

        let arc = Arc::new(PackagesStateInner::new(collect_packages(collection)));
        self.inner.store(Some(arc.clone()));

        drop(guard);

        Ok(PackagesStateRef {
            arc,
            _phantom_data: PhantomData,
        })
    }

    pub fn get(&self) -> Option<PackagesVersionRef<'_>> {
        let loaded = self.inner.load_full()?;
        Some(PackagesVersionRef {
            arc: loaded,
            _phantom_data: PhantomData,
        })
    }

    pub fn clear_cache(&self) {
        self.inner.store(None);
    }
}

pub struct PackagesStateRef<'a> {
    arc: Arc<PackagesStateInner>,
    _phantom_data: PhantomData<&'a ()>,
}

impl PackagesStateRef<'_> {
    pub fn collection(&self) -> &PackageCollection {
        self.arc.data.backing_cart()
    }

    pub fn packages(&self) -> impl Iterator<Item = &PackageInfo<'_>> {
        self.arc.data.get().packages.iter()
    }

    pub async fn map_yoke<'this, P, F, E, Fut>(
        &'this self,
        f: F,
    ) -> Result<Yoke<P, Arc<PackageCollection>>, E>
    where
        P: for<'a> Yokeable<'a>,
        Fut: Future<Output = Result<<P as Yokeable<'this>>::Output, E>>,
        F: FnOnce(&'this PackageCollection) -> Fut,
    {
        self.arc
            .data
            .try_map_project_async(|collection, _, _| f(collection))
            .await
    }
}

pub struct PackagesVersionRef<'a> {
    arc: Arc<PackagesStateInner>,
    _phantom_data: PhantomData<&'a ()>,
}

#[allow(dead_code)]
impl PackagesVersionRef<'_> {
    pub fn collection(&self) -> &PackageCollection {
        self.arc.data.backing_cart()
    }

    pub fn collection_arc(&self) -> Arc<PackageCollection> {
        self.arc.data.backing_cart().clone()
    }

    pub fn packages(&self) -> &[PackageInfo<'_>] {
        &self.arc.data.get().packages
    }

    pub async fn map_yoke<'this, P, F, E, Fut>(
        &'this self,
        f: F,
    ) -> Result<Yoke<P, Arc<PackageCollection>>, E>
    where
        P: for<'a> Yokeable<'a>,
        Fut: Future<Output = Result<<P as Yokeable<'this>>::Output, E>>,
        F: FnOnce(&'this PackageCollection, &'this [PackageInfo]) -> Fut,
    {
        self.arc
            .data
            .try_map_project_async(|collection, packages, _| f(collection, &packages.packages))
            .await
    }
}

/// Returns whether the repository is hidden on the GUI.
fn is_hidden_repository(hidden: &IndexSet<String>, repo: &LocalCachedRepository) -> bool {
    let id = repo.id().or(repo.url().map(url::Url::as_str));
    id.is_some_and(|id| hidden.contains(id))
}

/// Writes the repository ids in the fetched cache back to the settings, like vrc-get cli does.
pub async fn update_repository_ids(
    settings: &SettingsState,
    io: &DefaultEnvironmentIo,
    collection: &PackageCollection,
) {
    let result = async {
        let mut settings = settings.load_mut(io).await?;
        if settings.update_id(collection) {
            settings.require_save();
        }
        settings.maybe_save().await
    }
    .await;
    if let Err(e) = result {
        log::error!("updating repository ids in settings: {e}");
    }
}
