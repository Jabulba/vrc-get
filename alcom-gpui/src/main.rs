/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! Binary entry point: logging, tokio runtime, dev single-instance, GPUI app.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use alcom_gpui::cutover::{REGISTRATION_POLICY, RegistrationPolicy};
use anyhow::Context as _;
use std::sync::Arc;

use alcom_core::state::{GuiConfigState, PackagesState, SettingsState};
use alcom_gpui::{app, cli, i18n::LocaleSet, identity, single_instance};

fn main() {
    #[cfg(target_os = "macos")]
    if alcom_gpui::updater::UpdaterService::has_built_in_feeds() {
        alcom_core::updater::macos::try_run_updater_helper();
    }

    if let Err(err) = real_main() {
        // The logger may not be up yet; report on stderr directly.
        eprintln!("alcom-gpui: {err:?}");
        std::process::exit(1);
    }
}

fn real_main() -> anyhow::Result<()> {
    // Exercise the packaged executable before touching a profile or forwarding
    // arguments to a running instance. The packager reads the binary's identity.
    if std::env::args_os().skip(1).eq(["--check-package"]) {
        LocaleSet::for_workspace().context("parsing the embedded locales")?;
        anyhow::ensure!(REGISTRATION_POLICY == RegistrationPolicy::Dev);
        anyhow::ensure!(!alcom_gpui::updater::UpdaterService::has_built_in_feeds());
        println!(
            "{}",
            serde_json::json!({
                "name": identity::DEV_APP_NAME,
                "id": identity::DEV_APP_ID,
                "version": env!("CARGO_PKG_VERSION"),
                "arch": std::env::consts::ARCH,
            })
        );
        return Ok(());
    }

    // Logger first: everything after this can log. Same portable logger as
    // the shipping GUI (stderr + the shared ALCOM log folder).
    let io = alcom_core::logging::initialize_logger();

    let mut argv: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();

    // A running instance may have a different working directory.
    cli::resolve_file_arguments(&mut argv);

    // The core operations are async over tokio (databases, filesystem, HTTP).
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .context("building the tokio runtime")?;
    let tokio = runtime.handle().clone();

    let settings = Arc::new(SettingsState::new());
    let packages = Arc::new(PackagesState::new());
    let http = alcom_core::state::new_http_client(identity::dev_user_agent());
    // The GUI config carries the persisted language (ticket #011); the
    // locales are the nine embedded JSON5 files, parsed once at startup.
    let config = Arc::new(
        runtime
            .block_on(GuiConfigState::new_load(&io))
            .context("loading the GUI config")?,
    );
    let locales = Arc::new(LocaleSet::for_workspace().context("parsing the embedded locales")?);

    let env = app::AppEnv {
        io,
        settings,
        packages,
        http,
        config,
        locales,
        tokio,
        changes: Arc::new(alcom_core::state::ChangesState::default()),
        unity_state: Arc::new(alcom_core::state::UnityProjectState::new(
            alcom_core::os::UnityRuntimeCache::new(),
        )),
        unity_hub_update: Arc::new(alcom_core::unity_hub_update::UnityHubUpdateState::new()),
    };

    // Dev-scoped single instance: a second dev launch forwards its argv to
    // this instance and exits. The endpoint carries only the dev identity,
    // so the shipping app's single instance is never involved.
    match single_instance::claim(&argv).context("claiming the dev-instance endpoint")? {
        single_instance::Instance::Primary(forwarded) => {
            // Blocks until the app exits; the runtime outlives it.
            app::run(env, argv, Some(forwarded));
        }
        single_instance::Instance::Forwarded => {
            log::info!("another alcom-gpui dev instance is running; argv forwarded, exiting");
        }
        single_instance::Instance::Unsupported => {
            log::warn!("no single-instance endpoint on this platform; running without it");
            app::run(env, argv, None);
        }
    }

    Ok(())
}
