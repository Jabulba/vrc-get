/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! Application bootstrap: the main window, key bindings, the development
//! identity, window-state persistence, deep-link delivery, the OS-registration
//! cutover seam, and the forwarded-argv handling of the dev single-instance
//! loop.

use crate::projects_view::ProjectsView;
use crate::{cutover, i18n::LocaleSet, identity, window_state};
use alcom_core::config::{WindowPosition, WindowSize};
use alcom_core::logging::LogEntry;
use alcom_core::state::{GuiConfigState, PackagesState, SettingsState, UnityProjectState};
use alcom_core::unity_hub_update::UnityHubUpdateState;
use gpui::{
    App, AppContext as _, Bounds, KeyBinding, Pixels, PlatformDisplay, QuitMode, Size,
    TitlebarOptions, WeakEntity, Window, WindowBounds, WindowOptions, WindowVisibility, point,
    prelude::*, px, size,
};
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use vrc_get_vpm::io::DefaultEnvironmentIo;

/// The inputs shared by every part of the dev app: the environment IO, the
/// shared core state, the HTTP client the repository operations run on, the
/// persisted gui config (window state, language persistence, and the
/// registration gate), the embedded locales, and the tokio runtime handle the
/// core operations run on.
#[derive(Clone)]
pub struct AppEnv {
    pub io: DefaultEnvironmentIo,
    pub settings: Arc<SettingsState>,
    pub packages: Arc<PackagesState>,
    pub http: reqwest::Client,
    pub config: Arc<GuiConfigState>,
    pub locales: Arc<LocaleSet>,
    pub tokio: tokio::runtime::Handle,
    /// The shared pending-changes cache (ticket #014): the manage screen's
    /// create-changes and apply flows coordinate through it (the old GUI's
    /// `ChangesState` managed resource).
    pub changes: Arc<alcom_core::state::ChangesState>,
    /// The shared Unity state (ticket #013): the opening marks and the
    /// editor-readiness cache the Unity status poll and the Open Unity flow
    /// share (the old GUI's `state::UnityProjectState` managed resource).
    pub unity_state: Arc<UnityProjectState>,
    /// The Unity Hub version-list refresh (ticket #025): the old GUI's
    /// `update_unity_paths_from_unity_hub` singleton — refreshes the
    /// installed-editor list from Unity Hub and lets the open-Unity flow
    /// wait for an in-progress refresh before launching.
    pub unity_hub_update: Arc<UnityHubUpdateState>,
}

impl AppEnv {
    pub(crate) fn language(&self) -> crate::i18n::Language {
        crate::i18n::Language::language_for_code(&self.config.get().language)
    }
}

/// For workflows that alternate between GPUI and Tokio (e.g. a picker
/// followed by filesystem work), scope the thread-local runtime to one
/// poll. Foreground tasks can resume and complete in any order.
pub(crate) fn spawn_foreground(
    env: &AppEnv,
    cx: &gpui::Context<ProjectsView>,
    run: impl AsyncFnOnce(WeakEntity<ProjectsView>, &mut gpui::AsyncApp) + 'static,
) -> gpui::Task<()> {
    let handle = env.tokio.clone();
    cx.spawn(async move |view, cx| {
        let mut workflow = std::pin::pin!(run(view, cx));
        std::future::poll_fn(|cx| {
            let _entered = handle.enter();
            workflow.as_mut().poll(cx)
        })
        .await
    })
}

/// The root view handle slot, filled when the main window is created so the
/// single-instance forward loop can deliver deep links to the running view.
pub(crate) type RootViewSlot = Arc<Mutex<Option<WeakEntity<ProjectsView>>>>;

/// Forwarded-argv batches that arrived before the root view existed.
///
/// The old UI never drops a deep link that arrives before its page is up:
/// `on_deep_link` parks the parsed link in the pending add-repository queue
/// (the GUI layer's pending-import queue parks the repositories-file form),
/// and the repositories page drains the queues on mount. This slot is the
/// dev app's counterpart: whole argv batches, parked in arrival order and
/// replayed when the main window's view is created.
pub(crate) type PendingArgvSlot = Arc<Mutex<Vec<Vec<String>>>>;

/// The old `TauriLogSink` (ticket #018): forwards every logged entry to
/// the main window's drain task. The old sink emitted the `log` event;
/// the Providers' listener and the log page's listener consumed it.
struct UiLogSink {
    tx: UnboundedSender<LogEntry>,
}

impl alcom_core::logging::LogSink for UiLogSink {
    fn on_log(&self, entry: &LogEntry) {
        // A dead receiver means the window is gone; the entry still
        // reached the ring buffer and the log file.
        let _ = self.tx.send(entry.clone());
    }
}

/// The old UI's dev-switcher keys: `Cmd-…` on macOS, `Ctrl-…` elsewhere.
fn platform_keystroke(macos: &'static str, other: &'static str) -> &'static str {
    if cfg!(target_os = "macos") {
        macos
    } else {
        other
    }
}
/// Runs the GPUI application. Blocks until the app exits.
pub fn run(env: AppEnv, argv: Vec<String>, forwarded: Option<UnboundedReceiver<Vec<String>>>) {
    // The OS can deliver several URLs together, including file:// URLs,
    // before the root view is ready. Listening does not register a handler.
    let app = gpui_platform::application();
    let (open, opened) = tokio::sync::mpsc::unbounded_channel();
    app.on_open_urls(move |urls| {
        let _ = open.send(urls);
    });
    app.with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx: &mut App| {
            // Development identity: distinct window class / bundle ID, and no
            // OS registrations at all, so the dev app never conflicts with the
            // shipping app.
            cx.set_app_identity(identity::DEV_APP_ID, identity::DEV_APP_NAME);

            cx.bind_keys([
                KeyBinding::new("f5", crate::projects_view::RefreshProjects, None),
                // The old UI's find key: F3, or Cmd-F/Ctrl-F, focuses the
                // header's search box (`isFindKey` in `lib/events.ts`).
                KeyBinding::new("f3", crate::projects_view::FocusSearch, None),
                KeyBinding::new(
                    platform_keystroke("cmd-f", "ctrl-f"),
                    crate::projects_view::FocusSearch,
                    None,
                ),
                // The old UI's dev-only language switcher (Ctrl+L / Cmd+L,
                // Shift reverses); this scaffold is a dev build, so the
                // bindings are always on.
                KeyBinding::new(
                    platform_keystroke("cmd-l", "ctrl-l"),
                    crate::projects_view::CycleLanguageNext,
                    None,
                ),
                KeyBinding::new(
                    platform_keystroke("cmd-shift-l", "ctrl-shift-l"),
                    crate::projects_view::CycleLanguagePrevious,
                    None,
                ),
            ]);

            // OS-registration seam: the dev build registers nothing with the OS
            // (ticket #019); cutover (#024) flips `cutover::REGISTRATION_POLICY`.
            startup_registrations(&env);

            let root_view: RootViewSlot = Arc::new(Mutex::new(None));
            let pending_argv: PendingArgvSlot = Arc::new(Mutex::new(Vec::new()));

            // The old `TauriLogSink` (ticket #018): live entries go to
            // this channel; the drain below turns them into the old
            // Providers' toasts and the log page's appends.
            let (log_tx, log_rx) = tokio::sync::mpsc::unbounded_channel();
            alcom_core::logging::set_log_sink(Some(Arc::new(UiLogSink { tx: log_tx })));

            let root_view_for_drain = root_view.clone();
            cx.spawn(async move |cx| {
                let mut rx = log_rx;
                while let Some(entry) = rx.recv().await {
                    let Some(entity) = root_view_for_drain
                        .lock()
                        .unwrap()
                        .as_ref()
                        .and_then(|weak| weak.upgrade())
                    else {
                        // The window is not up (or gone): the entry still
                        // reached the ring buffer, and the mount replay
                        // covers everything up to the window's creation.
                        continue;
                    };
                    cx.update(|cx| {
                        entity.update(cx, |view, cx| view.log_entry_event(entry, cx));
                    });
                }
            })
            .detach();

            open_main_window(
                cx,
                env.clone(),
                root_view.clone(),
                pending_argv.clone(),
                argv,
            );

            // Subscribe the sidebar before the delayed startup scan. Until
            // the first result, an empty cache does not mean Unity is missing.
            {
                let env = env.clone();
                env.tokio.spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_secs(1)).await;
                    match env
                        .unity_hub_update
                        .update(&env.settings, &env.config, &env.io)
                        .await
                    {
                        Ok(true) => log::info!("finished updating unity from unity hub"),
                        Ok(false) => log::error!("Unity Hub not found"),
                        Err(err) => {
                            log::error!("failed to update unity from unity hub: {err}");
                        }
                    }
                });
            }

            // Both platform opens and second launches raise this window.
            for mut incoming in [forwarded, Some(opened)].into_iter().flatten() {
                let root_view = root_view.clone();
                let pending_argv = pending_argv.clone();
                cx.spawn(async move |cx| {
                    while let Some(args) = incoming.recv().await {
                        cx.update(|cx| {
                            for handle in cx.windows() {
                                // The old UI's `unminimize` + `set_focus`,
                                // with the errors logged like the old UI's.
                                // gpui 0.3.0 has no un-minimize API: on X11
                                // the activation message also restores
                                // iconified windows on the common window
                                // managers; Wayland activates through
                                // xdg-activation. The app-level `cx.activate`
                                // below is a no-op on Linux (a gpui platform
                                // gap), so the per-window call is the
                                // effective raise.
                                if let Err(err) = cx.update_window(handle, |_view, window, _app| {
                                    window.activate_window()
                                }) {
                                    log::error!("error while activating window: {err}");
                                }
                            }
                            cx.activate(true);
                            route_forwarded_args(&root_view, &pending_argv, cx, args);
                        });
                    }
                })
                .detach();
            }

            cx.activate(true);
        });
}

/// Routes one forwarded-argv batch to the running root view when it exists;
/// otherwise parks the batch in [`PendingArgvSlot`] for the replay when the
/// main window comes up. The old UI never drops a forwarded deep link: it
/// queues the parsed link (the pending add-repository / pending-import
/// queues) and the repositories page drains them on mount. An empty batch
/// is a no-op, mirroring the old `process_args`' `args.len() <= 1` early
/// return.
pub(crate) fn route_forwarded_args(
    root_view: &RootViewSlot,
    pending: &PendingArgvSlot,
    cx: &mut App,
    args: Vec<String>,
) {
    if args.is_empty() {
        return;
    }
    match root_view
        .lock()
        .unwrap()
        .as_ref()
        .and_then(|weak| weak.upgrade())
    {
        Some(entity) => entity.update(cx, |view, cx| view.deliver_cli_args(cx, args)),
        None => {
            log::info!("parking open request until the main window is ready");
            pending.lock().unwrap().push(args);
        }
    }
}

/// Replays the parked argv batches to the root view — the counterpart of the
/// old UI's drain-on-mount. Called when the main window's view is created;
/// batches that still find no view go back to the park, so nothing is ever
/// dropped.
pub(crate) fn replay_parked_args(
    root_view: &RootViewSlot,
    pending: &PendingArgvSlot,
    cx: &mut App,
) {
    let parked = std::mem::take(&mut *pending.lock().unwrap());
    for args in parked {
        route_forwarded_args(root_view, pending, cx, args);
    }
}

fn startup_registrations(env: &AppEnv) {
    let enabled = env.config.get().use_alcom_for_vcc_protocol;
    env.tokio.spawn(cutover::register_vcc(enabled));
}

fn open_main_window(
    cx: &mut App,
    env: AppEnv,
    root_view: RootViewSlot,
    pending_argv: PendingArgvSlot,
    startup_args: Vec<String>,
) {
    // Restore the saved window geometry (ticket #019).
    let bounds = initial_window_bounds(&env, cx);

    cx.open_window(
        WindowOptions {
            window_bounds: Some(bounds),
            titlebar: Some(TitlebarOptions {
                title: Some(identity::DEV_APP_NAME.into()),
                ..Default::default()
            }),
            // Distinct WM_CLASS / Wayland app id so the dev window never
            // groups with the shipping app.
            app_id: Some(identity::DEV_APP_ID.to_string()),
            ..Default::default()
        },
        move |_window, cx| {
            let env_for_view = env.clone();
            let view = cx.new(|cx| {
                // Window-state persistence (ticket #019): capture the geometry
                // on every change and save it after a 1s quiet period,
                // mirroring the old UI's debounced save.
                let snapshot_slot: Arc<Mutex<Option<window_state::WindowStateSnapshot>>> =
                    Arc::new(Mutex::new(None));
                let debouncer = {
                    let config = env_for_view.config.clone();
                    let slot = snapshot_slot.clone();
                    window_state::Debouncer::new(&env_for_view.tokio, move || {
                        let config = config.clone();
                        let slot = slot.clone();
                        async move {
                            let snapshot = *slot.lock().unwrap();
                            if let Some(snapshot) = snapshot {
                                window_state::save_snapshot(&config, &snapshot).await;
                            }
                        }
                    })
                };
                let slot_for_observe = snapshot_slot;
                cx.observe_window_bounds(_window, move |_, window, _cx| {
                    *slot_for_observe.lock().unwrap() = Some(read_window_snapshot(window));
                    debouncer.trigger(window_state::SAVE_DEBOUNCE);
                })
                .detach();
                ProjectsView::new(env_for_view)
            });
            // Register the root view so the forward loop can deliver links.
            *root_view.lock().unwrap() = Some(view.downgrade());
            // The old Providers' mount effect (ticket #018): replay the
            // ring buffer through the toast rules. Entries that arrived
            // after the sink was installed but before this window was up
            // were dropped by the drain (no entity yet); this snapshot
            // covers them.
            let pre_sink = alcom_core::logging::get_log_entries();
            view.update(cx, |view, cx| {
                for entry in pre_sink {
                    view.log_entry_event(entry, cx);
                }
            });
            // First load: the list renders through the core operations.
            view.update(cx, |view, cx| {
                view.watch_editor_installations(cx);
                view.confirm_installed_update(cx);
                view.refresh(cx);
            });
            // Deliver startup deep links now that the view exists.
            view.update(cx, |view, cx| view.deliver_cli_args(cx, startup_args));
            // Replay the forwarded batches parked while this window was
            // coming up (the old UI's drain-on-mount of its pending
            // deep-link queues). Arrival order: this process's startup
            // args first, then the forwarded batches.
            replay_parked_args(&root_view, &pending_argv, cx);
            view
        },
    )
    .detach_and_log_err(cx);
    log::info!(
        "opening the main window under dev identity {}",
        identity::DEV_APP_ID
    );
}

/// The window geometry to open with: the saved size, the saved position when
/// its title bar is reachable on a current monitor, else the OS default.
/// Mirrors the old UI's restore (`start.rs` + `window_placement.rs`).
fn initial_window_bounds(env: &AppEnv, cx: &App) -> WindowBounds {
    let config = env.config.get();
    let saved_size = config.window_size;
    // The old UI restores the saved size only when it is strictly larger than
    // the 100px floor (`start.rs`: `width > 100 && height > 100`).
    let has_saved_size = saved_size.width > window_state::MIN_PERSIST_SIZE
        && saved_size.height > window_state::MIN_PERSIST_SIZE;
    let target_size = if has_saved_size {
        size(px(saved_size.width as f32), px(saved_size.height as f32))
    } else {
        size(px(1024.0), px(768.0))
    };

    // The geometry to restore. The old UI sets size and position before
    // applying fullscreen, so the restored bounds keep the saved position.
    let restore = restore_bounds(config.window_position, target_size, cx);

    if config.fullscreen {
        // Mirror the old UI's `make_fullscreen_ish`: true fullscreen on
        // macOS, maximized on Windows/Linux.
        return if cfg!(target_os = "macos") {
            WindowBounds::Fullscreen(restore)
        } else {
            WindowBounds::Maximized(restore)
        };
    }

    WindowBounds::Windowed(restore)
}

/// Keep the window on the monitor containing most of its title bar. Visible
/// bounds and saved geometry are both logical pixels, even after a DPI change.
fn restore_bounds(
    saved_position: Option<WindowPosition>,
    target_size: Size<Pixels>,
    cx: &App,
) -> Bounds<Pixels> {
    if let Some(position) = saved_position {
        let origin = point(px(position.x as f32), px(position.y as f32));
        let saved = Bounds::new(origin, target_size);
        let monitor = cx
            .displays()
            .into_iter()
            .filter(|d| {
                window_state::title_bar_visible(
                    position,
                    target_size.width.as_f32(),
                    &[work_area_of(&**d)],
                )
            })
            .map(|d| d.visible_bounds())
            .max_by_key(|work| work.intersect(&saved).size.width);
        if let Some(work) = monitor {
            let size = target_size.min(&work.size);
            let origin = point(
                origin
                    .x
                    .clamp(work.left(), work.left() + (work.size.width - size.width)),
                origin
                    .y
                    .clamp(work.top(), work.top() + (work.size.height - size.height)),
            );
            return Bounds::new(origin, size);
        }
        log::info!(
            "saved window position ({}, {}) is not visible on any monitor; leaving it to the OS",
            position.x,
            position.y
        );
    }
    Bounds::centered(None, target_size, cx)
}

fn work_area_of(display: &dyn PlatformDisplay) -> window_state::WorkArea {
    let bounds = display.visible_bounds();
    window_state::WorkArea {
        x: bounds.origin.x.as_f32(),
        y: bounds.origin.y.as_f32(),
        width: bounds.size.width.as_f32(),
        height: bounds.size.height.as_f32(),
    }
}

/// Reads the window's current geometry into a snapshot for saving.
fn read_window_snapshot(window: &Window) -> window_state::WindowStateSnapshot {
    let bounds = window.bounds();
    window_state::WindowStateSnapshot {
        hidden: window.visibility() != WindowVisibility::Visible,
        fullscreen: fullscreen_ish(window),
        size: Some(WindowSize {
            width: bounds.size.width.as_f32() as u32,
            height: bounds.size.height.as_f32() as u32,
        }),
        position: Some(WindowPosition {
            x: bounds.origin.x.as_f32() as f64,
            y: bounds.origin.y.as_f32() as f64,
        }),
    }
}

/// Whether the window is in the old UI's "fullscreen-ish" state: true
/// fullscreen on macOS, maximized on Windows/Linux. Mirrors the old UI's
/// `is_fullscreen_ish`, so maximizing persists as the fullscreen flag
/// exactly like the shipping GUI.
fn fullscreen_ish(window: &Window) -> bool {
    if cfg!(target_os = "macos") {
        window.is_fullscreen()
    } else {
        window.is_maximized()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;
    #[gpui::test]
    async fn window_restores_within_the_scaled_work_area(cx: &mut TestAppContext) {
        cx.update(|app| {
            let work = app.primary_display().unwrap().visible_bounds();
            let position = Some(WindowPosition { x: 120., y: 55. });
            let normal = size(px(900.), px(600.));
            assert_eq!(
                restore_bounds(position, normal, app),
                Bounds::new(point(px(120.), px(55.)), normal)
            );
            let oversized = size(work.size.width * 2., work.size.height * 2.);
            assert_eq!(restore_bounds(position, oversized, app), work);
            assert_eq!(restore_bounds(None, oversized, app), work);
        });
    }

    /// A forwarded batch that arrives before the main window exists parks
    /// for the replay instead of being dropped — the old UI never drops a
    /// deep link that arrives before its page is up. An empty batch is a
    /// no-op (the old `process_args` returns on `args.len() <= 1`).
    #[gpui::test]
    async fn forwarded_batches_park_until_the_window_comes_up(cx: &mut TestAppContext) {
        let root_view: RootViewSlot = Arc::new(Mutex::new(None));
        let pending: PendingArgvSlot = Arc::new(Mutex::new(Vec::new()));

        let batch = vec!["vcc://vpm/addRepo?url=https://example.com".to_string()];
        cx.update(|app| route_forwarded_args(&root_view, &pending, app, batch.clone()));
        assert_eq!(
            pending.lock().unwrap().as_slice(),
            &[batch][..],
            "a batch forwarded during startup must park, never drop"
        );

        cx.update(|app| route_forwarded_args(&root_view, &pending, app, Vec::new()));
        assert_eq!(
            pending.lock().unwrap().len(),
            1,
            "an argument-less batch must not even reach the park"
        );
    }

    /// Replaying while the view is still down re-parks the batches (the
    /// replay is total: it never drops). The delivered-into-the-view half
    /// lives in projects_view.rs's
    /// `a_batch_parked_before_the_window_replays_into_the_view`.
    #[gpui::test]
    async fn replay_without_a_view_keeps_batches_parked(cx: &mut TestAppContext) {
        let root_view: RootViewSlot = Arc::new(Mutex::new(None));
        let pending: PendingArgvSlot = Arc::new(Mutex::new(Vec::new()));

        let batch = vec!["frobnicate".to_string()];
        cx.update(|app| route_forwarded_args(&root_view, &pending, app, batch.clone()));
        cx.update(|app| replay_parked_args(&root_view, &pending, app));
        assert_eq!(
            pending.lock().unwrap().as_slice(),
            &[batch][..],
            "a batch replayed while the view is down must go back to the park"
        );
    }
}
