/*
 * Copyright (c) 2023 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

use super::profile::Snapshot;
use crate::config::{GpuiPreferences, GuiConfig};
use arc_swap::ArcSwap;
use std::io;
use std::ops::{Deref, DerefMut};
use std::sync::Arc;
use tokio::sync::{Mutex, MutexGuard};
use vrc_get_vpm::io::{DefaultEnvironmentIo, IoTrait};

const SHARED: &str = "vrc-get/gui-config.json";
const NATIVE: &str = "vrc-get/gpui-config.json";
const LOCK: &str = "gpui-config.lock";

pub struct GuiConfigState {
    inner: ArcSwap<GuiConfig>,
    io: DefaultEnvironmentIo,
    mut_lock: Mutex<()>,
}

impl GuiConfigState {
    pub async fn new_load(io: &DefaultEnvironmentIo) -> io::Result<Self> {
        let _file = super::profile::lock(io, LOCK).await?;
        let shared = Snapshot::read(io, SHARED).await?;
        let mut config = decode_shared(&shared).unwrap_or_else(|error| {
            // Keep the original file intact if another app is rewriting it.
            // Edits will retry the read and fail safely if it is still invalid.
            log::error!("Cannot read gui-config.json: {error}");
            GuiConfig::default()
        });
        // ALCOM drops unknown keys even on window resize. Import the old
        // layout before the first edit, without rewriting ALCOM's file.
        if let Some(native) = load_native(io).await? {
            config.gpui = native;
        } else if config.gpui != GpuiPreferences::default() {
            save_native(io, &config.gpui).await?;
        }
        Ok(Self {
            inner: ArcSwap::from_pointee(config),
            io: io.clone(),
            mut_lock: Mutex::new(()),
        })
    }

    pub fn get(&self) -> GuiConfigRef {
        GuiConfigRef(self.inner.load_full())
    }

    pub async fn reload(&self) -> io::Result<()> {
        let current = self.load_mut().await?;
        self.inner.store(Arc::new(current.config));
        Ok(())
    }

    pub async fn load_mut(&self) -> io::Result<GuiConfigMutRef<'_>> {
        let lock = self.mut_lock.lock().await;
        let file = super::profile::lock(&self.io, LOCK).await?;
        super::profile::check_available()?;
        let shared = Snapshot::read(&self.io, SHARED).await?;
        let mut config = decode_shared(&shared)?;
        if let Some(native) = load_native(&self.io).await? {
            config.gpui = native;
        }
        Ok(GuiConfigMutRef {
            original_shared: serde_json::to_vec_pretty(&config)?,
            shared,
            original_native: config.gpui.clone(),
            config,
            state: self,
            _guard: lock,
            _file: file,
        })
    }
}

pub struct GuiConfigRef(Arc<GuiConfig>);

impl Deref for GuiConfigRef {
    type Target = GuiConfig;

    fn deref(&self) -> &GuiConfig {
        &self.0
    }
}

pub struct GuiConfigMutRef<'s> {
    config: GuiConfig,
    shared: Snapshot,
    original_shared: Vec<u8>,
    original_native: GpuiPreferences,
    state: &'s GuiConfigState,
    _guard: MutexGuard<'s, ()>,
    _file: std::fs::File,
}

impl GuiConfigMutRef<'_> {
    pub async fn save(self) -> io::Result<()> {
        super::profile::check_available()?;
        let io = &self.state.io;
        let shared = serde_json::to_vec_pretty(&self.config)?;
        if shared != self.original_shared {
            self.shared.verify().await?;
            io.write_atomic(SHARED.as_ref(), &shared).await?;
        }
        if self.config.gpui != self.original_native {
            save_native(io, &self.config.gpui).await?;
        }
        self.state.inner.store(Arc::new(self.config));
        Ok(())
    }
}

async fn load_native(io: &DefaultEnvironmentIo) -> io::Result<Option<GpuiPreferences>> {
    let path = io.resolve(NATIVE.as_ref());
    let bytes = match tokio::fs::read(&path).await {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    match serde_json::from_slice(&bytes) {
        Ok(prefs) => Ok(Some(prefs)),
        Err(error) => {
            // Only GPUI writes this file and both callers hold the profile
            // lock. Never move the shared file, which may still be in use.
            let backup = path.with_extension(format!("json.bak.{}", uuid::Uuid::new_v4()));
            tokio::fs::rename(&path, &backup).await?;
            log::error!(
                "Saved unreadable GPUI preferences to {}: {error}",
                backup.display()
            );
            Ok(None)
        }
    }
}

async fn save_native(io: &DefaultEnvironmentIo, prefs: &GpuiPreferences) -> io::Result<()> {
    io.write_atomic(NATIVE.as_ref(), &serde_json::to_vec_pretty(prefs)?)
        .await
}

impl Deref for GuiConfigMutRef<'_> {
    type Target = GuiConfig;

    #[inline(always)]
    fn deref(&self) -> &GuiConfig {
        &self.config
    }
}

impl DerefMut for GuiConfigMutRef<'_> {
    #[inline(always)]
    fn deref_mut(&mut self) -> &mut GuiConfig {
        &mut self.config
    }
}

fn decode_shared(file: &Snapshot) -> io::Result<GuiConfig> {
    let Some(bytes) = &file.contents else {
        return Ok(GuiConfig::default());
    };
    let mut config = serde_json::from_slice::<GuiConfig>(bytes)?;
    config.fix_defaults();
    Ok(config)
}
