/*
 * Copyright (c) 2023 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

use super::profile::Snapshot;
use arc_swap::ArcSwapOption;
use std::backtrace::Backtrace;
use std::io;
use std::marker::PhantomData;
use std::mem::forget;
use std::ops::{Deref, DerefMut};
use std::sync::Arc;
use std::thread::panicking;
use std::time::{Duration, Instant};
use tokio::sync::{Mutex, MutexGuard};
use vrc_get_vpm::environment::Settings;
use vrc_get_vpm::io::DefaultEnvironmentIo;

struct SettingsInner {
    settings: Settings,
    loaded_at: Instant,
}

impl SettingsInner {
    fn new(settings: Settings) -> Self {
        Self {
            settings,
            loaded_at: Instant::now(),
        }
    }

    fn is_new(&self) -> bool {
        self.loaded_at.elapsed() < Duration::from_secs(1)
    }
}

pub struct SettingsState {
    inner: ArcSwapOption<SettingsInner>,
    load_lock: Mutex<()>,
}
impl Default for SettingsState {
    fn default() -> Self {
        Self::new()
    }
}

impl SettingsState {
    pub fn new() -> Self {
        Self {
            inner: ArcSwapOption::default(),
            load_lock: Mutex::new(()),
        }
    }

    pub async fn load(&self, io: &DefaultEnvironmentIo) -> io::Result<SettingsRef<'_>> {
        // If the data is new enough, we can use it.
        let inner = self.inner.load_full();
        if let Some(inner) = inner.filter(|x| x.is_new()) {
            return Ok(SettingsRef::new(inner));
        }

        let guard = self.load_lock.lock().await;

        // Recheck after lock to get loaded from another thread
        let inner = self.inner.load_full();
        if let Some(inner) = inner.filter(|x| x.is_new()) {
            return Ok(SettingsRef::new(inner));
        }

        // Loaded data is too old, reload it
        let arc = Arc::new(SettingsInner::new(Settings::load(io).await?));

        self.inner.store(Some(arc.clone()));

        drop(guard); // free the lock

        Ok(SettingsRef::new(arc))
    }

    pub async fn load_mut<'a>(
        &'a self,
        io: &'a DefaultEnvironmentIo,
    ) -> io::Result<SettingMutRef<'a>> {
        // Repository indices and project paths must be checked against the
        // current files, even when our read cache is less than a second old.
        let guard = self.write_guard(io).await?;
        let (vcc, vrc_get) = tokio::try_join!(
            Snapshot::read(io, "settings.json"),
            Snapshot::read(io, "vrc-get/settings.json"),
        )?;
        Ok(SettingMutRef {
            owned: SettingsInner::new(Settings::load(io).await?),
            cache_slot: &self.inner,
            guard,
            io,
            vcc,
            vrc_get,
            save_checker: UnsavedDropChecker::new(),
        })
    }

    // ProjectManagement::start saves both settings.json and LiteDB, even
    // during a refresh. Always acquire them in this order.
    pub(crate) async fn project_edit(
        &self,
        io: &DefaultEnvironmentIo,
    ) -> io::Result<impl Send + '_> {
        let settings = self.write_guard(io).await?;
        let database = super::profile::database_write(io).await?;
        Ok((database, settings))
    }

    async fn write_guard(&self, io: &DefaultEnvironmentIo) -> io::Result<SettingsWriteGuard<'_>> {
        let guard = self.load_lock.lock().await;
        let file = super::profile::lock(io, "gpui-settings.lock").await?;
        super::profile::check_available()?;
        self.inner.store(None);
        Ok(SettingsWriteGuard {
            _guard: guard,
            _file: file,
        })
    }
}

pub struct SettingsRef<'a> {
    arc: Arc<SettingsInner>,
    _phantom_data: PhantomData<&'a ()>,
}

impl SettingsRef<'_> {
    fn new(arc: Arc<SettingsInner>) -> Self {
        Self {
            arc,
            _phantom_data: PhantomData,
        }
    }
}

impl Deref for SettingsRef<'_> {
    type Target = Settings;

    #[inline(always)]
    fn deref(&self) -> &Settings {
        &self.arc.settings
    }
}

pub struct SettingMutRef<'s> {
    owned: SettingsInner,
    cache_slot: &'s ArcSwapOption<SettingsInner>,
    guard: SettingsWriteGuard<'s>,
    io: &'s DefaultEnvironmentIo,
    vcc: Snapshot,
    vrc_get: Snapshot,
    save_checker: UnsavedDropChecker,
}

impl SettingMutRef<'_> {
    pub async fn save(self) -> io::Result<()> {
        // We're doing the save, so we don't need to check for it
        forget(self.save_checker);
        tokio::try_join!(self.vcc.verify(), self.vrc_get.verify())?;
        super::profile::check_available()?;
        self.owned.settings.save(self.io).await?;
        // then, save to cache
        // since we've saved that, renew the loaded_at
        self.cache_slot
            .store(Some(Arc::new(SettingsInner::new(self.owned.settings))));
        // finally, release the lock
        drop(self.guard);
        Ok(())
    }

    pub fn require_save(&mut self) {
        self.save_checker.require_save();
    }

    pub async fn maybe_save(self) -> io::Result<()> {
        if self.save_checker.should_save {
            self.save().await
        } else {
            // skip should_save in drop
            forget(self.save_checker);
            // we're owning the settings so return to cache
            self.cache_slot.store(Some(Arc::new(self.owned)));
            Ok(())
        }
    }
}

impl Deref for SettingMutRef<'_> {
    type Target = Settings;

    #[inline(always)]
    fn deref(&self) -> &Settings {
        &self.owned.settings
    }
}

impl DerefMut for SettingMutRef<'_> {
    #[inline(always)]
    fn deref_mut(&mut self) -> &mut Settings {
        &mut self.owned.settings
    }
}

struct SettingsWriteGuard<'s> {
    _guard: MutexGuard<'s, ()>,
    _file: std::fs::File,
}

struct UnsavedDropChecker {
    should_save: bool,
}

impl UnsavedDropChecker {
    fn new() -> Self {
        Self { should_save: false }
    }

    pub(crate) fn require_save(&mut self) {
        self.should_save = true;
    }
}

impl Drop for UnsavedDropChecker {
    fn drop(&mut self) {
        if self.should_save && !panicking() {
            let trace = Backtrace::capture();
            log::error!("dropped without save: {trace}");
        }
    }
}
