/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! Window geometry and fullscreen-state persistence (ticket #019).
//!
//! Mirrors the old UI's behavior (`vrc-get-gui` `start.rs` + `start/
//! window_placement.rs`):
//! - resize/move events are coalesced by a debouncer and the state is saved
//!   one second after the last event;
//! - a hidden (minimized) window, or a window smaller than 100 logical pixels,
//!   is not saved;
//! - fullscreen saves `fullscreen = true` and keeps the size/position from
//!   before going fullscreen;
//! - on restore the saved position is used only when its title bar is
//!   reachable on one of the current monitors, otherwise the OS decides.
//!
//! The decision functions ([`decide_save`], [`apply_save`], [`title_bar_visible`])
//! are pure and unit-tested without a window; the [`Debouncer`] is tested with
//! tokio's paused time; [`save_snapshot`] is tested against a temporary
//! [`GuiConfigState`] round-trip.

use alcom_core::config::{GuiConfig, WindowPosition, WindowSize};
use alcom_core::state::GuiConfigState;
use std::time::Duration;

/// The debounce interval for saving window state. Mirrors the old UI's
/// `Duration::from_secs(1)`.
pub const SAVE_DEBOUNCE: Duration = Duration::from_secs(1);

/// A window smaller than this (in either dimension, logical pixels) is treated
/// as transient — e.g. minimized — and not persisted. Mirrors the old UI's
/// `< 100` guard.
pub const MIN_PERSIST_SIZE: u32 = 100;

/// The assumed title-bar height, in logical pixels, used by the saved-position
/// visibility check. Mirrors `window_placement.rs`.
pub const TITLE_BAR_HEIGHT: f32 = 32.0;

/// The minimum overlap, in logical pixels, between the title bar and a
/// monitor's work area for the saved position to be restored. Mirrors
/// `window_placement.rs`.
pub const MIN_VISIBLE_SIZE: (f32, f32) = (100.0, 16.0);

/// An axis-aligned rectangle in desktop coordinates, for the title-bar
/// visibility check.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WorkArea {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl WorkArea {
    fn left(&self) -> f32 {
        self.x
    }
    fn top(&self) -> f32 {
        self.y
    }
    fn right(&self) -> f32 {
        self.x + self.width
    }
    fn bottom(&self) -> f32 {
        self.y + self.height
    }
}

/// A snapshot of the window's current geometry, read from the platform.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WindowStateSnapshot {
    /// Whether the window is hidden or minimized; its geometry is transient.
    pub hidden: bool,
    /// Whether the window is fullscreen.
    pub fullscreen: bool,
    /// The window's current size, in logical pixels.
    pub size: Option<WindowSize>,
    /// The window's current position on the desktop.
    pub position: Option<WindowPosition>,
}

/// What to do with the persisted config on save. Mirrors the old UI's
/// `save_window_state` decision tree.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SaveDecision {
    /// Save nothing: hidden/minimized, or too small to be meaningful.
    Skip,
    /// Fullscreen: record `fullscreen = true`, keeping the size/position from
    /// before going fullscreen.
    Fullscreen,
    /// Windowed: record `fullscreen = false` with the size and — when known —
    /// the position.
    Windowed {
        size: WindowSize,
        position: Option<WindowPosition>,
    },
}

/// Pure decision: given a snapshot, how should the window state be persisted?
pub fn decide_save(snapshot: &WindowStateSnapshot) -> SaveDecision {
    if snapshot.hidden {
        // Keep the state from before the window was minimized.
        return SaveDecision::Skip;
    }
    if snapshot.fullscreen {
        // Keep the size and position from before maximizing / fullscreening.
        return SaveDecision::Fullscreen;
    }
    match snapshot.size {
        Some(size) if size.width >= MIN_PERSIST_SIZE && size.height >= MIN_PERSIST_SIZE => {
            SaveDecision::Windowed {
                size,
                position: snapshot.position,
            }
        }
        // Too small (generally a minimized window): ignore it.
        _ => SaveDecision::Skip,
    }
}

/// Pure application: writes a [`SaveDecision`] into `config`.
pub fn apply_save(config: &mut GuiConfig, decision: &SaveDecision) {
    match decision {
        SaveDecision::Skip => {}
        SaveDecision::Fullscreen => {
            config.fullscreen = true;
            // Keep the size and position from before fullscreen.
        }
        SaveDecision::Windowed { size, position } => {
            config.fullscreen = false;
            config.window_size.width = size.width;
            config.window_size.height = size.height;
            if let Some(position) = position {
                config.window_position = Some(*position);
            }
        }
    }
}

/// Pure visibility check: whether the title bar of a window at the saved
/// position overlaps any of `work_areas` by at least [`MIN_VISIBLE_SIZE`].
/// Mirrors `window_placement.rs::restore_position` — when it returns false the
/// OS should decide the position.
pub fn title_bar_visible(
    saved: WindowPosition,
    window_width: f32,
    work_areas: &[WorkArea],
) -> bool {
    if !saved.x.is_finite() || !saved.y.is_finite() {
        return false;
    }
    let (min_width, min_height) = MIN_VISIBLE_SIZE;
    let left = saved.x as f32;
    let top = saved.y as f32;
    let right = left + window_width;
    let bottom = top + TITLE_BAR_HEIGHT;
    work_areas.iter().any(|work| {
        let width = right.min(work.right()) - left.max(work.left());
        let height = bottom.min(work.bottom()) - top.max(work.top());
        width >= min_width && height >= min_height
    })
}

/// Persists `snapshot` through `config`, applying the [`decide_save`] rules.
/// A [`SaveDecision::Skip`] is a no-op, matching the old UI.
pub async fn save_snapshot(config: &GuiConfigState, snapshot: &WindowStateSnapshot) {
    let decision = decide_save(snapshot);
    if decision == SaveDecision::Skip {
        return;
    }
    match config.load_mut().await {
        Ok(mut config) => {
            apply_save(&mut config, &decision);
            if let Err(err) = config.save().await {
                log::error!("failed to save window state: {err}");
            }
        }
        Err(err) => {
            log::error!("failed to load the gui config to save window state: {err}");
        }
    }
}

/// Coalesces rapid triggers, running `f` once the caller has been quiet for
/// the triggered duration. Mirrors the old UI's `Debouncer` (`start.rs`): each
/// trigger pushes the deadline out, and the callback runs after the quiet
/// period elapses. The background task runs on `handle`'s runtime, so the
/// debouncer works from a non-tokio thread (the GPUI main thread).
pub struct Debouncer {
    sender: tokio::sync::mpsc::UnboundedSender<tokio::time::Instant>,
}

impl Debouncer {
    pub fn new<F, Fut>(handle: &tokio::runtime::Handle, f: F) -> Self
    where
        F: Fn() -> Fut + Send + Sync + 'static,
        Fut: Future<Output = ()> + Send + 'static,
    {
        let (sender, mut receiver) = tokio::sync::mpsc::unbounded_channel();

        handle.spawn(async move {
            loop {
                let Some(mut wait_for) = receiver.recv().await else {
                    break; // The Debouncer is dropped
                };

                loop {
                    tokio::select! {
                        _ = tokio::time::sleep_until(wait_for) => break,
                        time = receiver.recv() => {
                            if let Some(time) = time {
                                wait_for = std::cmp::max(wait_for, time);
                            }
                        }
                    }
                }
                f().await;
            }
        });

        Self { sender }
    }

    pub fn trigger(&self, duration: Duration) {
        self.sender
            .send(tokio::time::Instant::now() + duration)
            .ok();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn snapshot(
        hidden: bool,
        fullscreen: bool,
        size: Option<(u32, u32)>,
        position: Option<(f64, f64)>,
    ) -> WindowStateSnapshot {
        WindowStateSnapshot {
            hidden,
            fullscreen,
            size: size.map(|(width, height)| WindowSize { width, height }),
            position: position.map(|(x, y)| WindowPosition { x, y }),
        }
    }

    #[test]
    fn hidden_window_is_not_saved() {
        // Mirrors the old UI: a minimized window keeps the state from before.
        let snap = snapshot(true, false, Some((1280, 720)), Some((10.0, 20.0)));
        assert_eq!(decide_save(&snap), SaveDecision::Skip);
    }

    #[test]
    fn too_small_window_is_not_saved() {
        let snap = snapshot(false, false, Some((99, 720)), None);
        assert_eq!(decide_save(&snap), SaveDecision::Skip);
        let snap = snapshot(false, false, Some((1280, 99)), None);
        assert_eq!(decide_save(&snap), SaveDecision::Skip);
        let snap = snapshot(false, false, None, None);
        assert_eq!(decide_save(&snap), SaveDecision::Skip);
    }

    #[test]
    fn fullscreen_saves_flag_and_keeps_geometry() {
        let snap = snapshot(false, true, Some((1280, 720)), Some((10.0, 20.0)));
        assert_eq!(decide_save(&snap), SaveDecision::Fullscreen);

        let mut config = GuiConfig {
            window_size: WindowSize {
                width: 1000,
                height: 800,
            },
            window_position: Some(WindowPosition { x: 5.0, y: 6.0 }),
            ..Default::default()
        };
        apply_save(&mut config, &SaveDecision::Fullscreen);
        assert!(config.fullscreen);
        // Size and position are kept from before fullscreen.
        assert_eq!(config.window_size.width, 1000);
        assert_eq!(config.window_size.height, 800);
        assert_eq!(
            config.window_position,
            Some(WindowPosition { x: 5.0, y: 6.0 })
        );
    }

    #[test]
    fn windowed_saves_size_and_position() {
        let snap = snapshot(false, false, Some((1280, 720)), Some((10.0, 20.0)));
        assert_eq!(
            decide_save(&snap),
            SaveDecision::Windowed {
                size: WindowSize {
                    width: 1280,
                    height: 720
                },
                position: Some(WindowPosition { x: 10.0, y: 20.0 }),
            }
        );

        let mut config = GuiConfig {
            fullscreen: true, // a previous fullscreen save
            ..Default::default()
        };
        apply_save(
            &mut config,
            &SaveDecision::Windowed {
                size: WindowSize {
                    width: 1280,
                    height: 720,
                },
                position: Some(WindowPosition { x: 10.0, y: 20.0 }),
            },
        );
        assert!(!config.fullscreen);
        assert_eq!(config.window_size.width, 1280);
        assert_eq!(config.window_size.height, 720);
        assert_eq!(
            config.window_position,
            Some(WindowPosition { x: 10.0, y: 20.0 })
        );
    }

    #[test]
    fn windowed_without_position_keeps_the_previous_one() {
        let mut config = GuiConfig {
            window_position: Some(WindowPosition { x: 7.0, y: 8.0 }),
            ..Default::default()
        };
        apply_save(
            &mut config,
            &SaveDecision::Windowed {
                size: WindowSize {
                    width: 900,
                    height: 600,
                },
                position: None,
            },
        );
        assert_eq!(config.window_size.width, 900);
        // Position is unknown, so the previous one is kept.
        assert_eq!(
            config.window_position,
            Some(WindowPosition { x: 7.0, y: 8.0 })
        );
    }

    #[test]
    fn title_bar_visibility_matches_the_old_ui_check() {
        let work = WorkArea {
            x: 0.0,
            y: 0.0,
            width: 1920.0,
            height: 1080.0,
        };

        // Comfortably on the monitor.
        assert!(title_bar_visible(
            WindowPosition { x: 100.0, y: 100.0 },
            800.0,
            &[work]
        ));
        // Off-screen entirely.
        assert!(!title_bar_visible(
            WindowPosition {
                x: 5000.0,
                y: 5000.0
            },
            800.0,
            &[work]
        ));
        // Non-finite coordinates are never visible.
        assert!(!title_bar_visible(
            WindowPosition {
                x: f64::NAN,
                y: 0.0
            },
            800.0,
            &[work]
        ));
        // Only a sliver of the title bar overlaps: below the minimum.
        // Title bar is 32 tall at y=1070 -> overlaps [1070,1080) = 10 < 16.
        assert!(!title_bar_visible(
            WindowPosition {
                x: 100.0,
                y: 1070.0
            },
            800.0,
            &[work]
        ));
        // Enough overlap: y=1060 -> [1060,1092) ∩ [0,1080) = 20 >= 16.
        assert!(title_bar_visible(
            WindowPosition {
                x: 100.0,
                y: 1060.0
            },
            800.0,
            &[work]
        ));
        // Too narrow horizontally: 50 wide < 100 minimum.
        assert!(!title_bar_visible(
            WindowPosition {
                x: 1900.0,
                y: 100.0
            },
            50.0,
            &[work]
        ));
        // No monitors at all.
        assert!(!title_bar_visible(
            WindowPosition { x: 100.0, y: 100.0 },
            800.0,
            &[]
        ));
    }

    #[tokio::test(start_paused = true)]
    async fn debouncer_defers_and_coalesces_triggers() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let counter = Arc::new(AtomicUsize::new(0));
        let handle = tokio::runtime::Handle::current();
        let debouncer = {
            let counter = counter.clone();
            Debouncer::new(&handle, move || {
                let counter = counter.clone();
                async move {
                    counter.fetch_add(1, Ordering::SeqCst);
                }
            })
        };

        // A trigger does not fire immediately; it waits out the duration.
        debouncer.trigger(SAVE_DEBOUNCE);
        tokio::time::advance(Duration::from_millis(900)).await;
        assert_eq!(counter.load(Ordering::SeqCst), 0, "must not fire early");

        // A second trigger before the first fires pushes the deadline out and
        // coalesces into a single run.
        debouncer.trigger(SAVE_DEBOUNCE);
        tokio::time::advance(Duration::from_millis(500)).await; // t = 1.4s, deadline 1.9s
        assert_eq!(
            counter.load(Ordering::SeqCst),
            0,
            "must not fire before the deferred deadline"
        );

        // Past the deferred deadline (1.9s): exactly one run.
        tokio::time::advance(Duration::from_millis(600)).await; // t = 2.0s
        tokio::task::yield_now().await;
        assert_eq!(
            counter.load(Ordering::SeqCst),
            1,
            "must fire exactly once after coalescing"
        );

        // A later trigger fires again.
        debouncer.trigger(SAVE_DEBOUNCE);
        tokio::time::advance(Duration::from_millis(1100)).await;
        tokio::task::yield_now().await;
        assert_eq!(counter.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn window_state_persists_across_restart() {
        let dir = tempfile::tempdir().unwrap();
        let io =
            vrc_get_vpm::io::DefaultEnvironmentIo::new(dir.path().to_path_buf().into_boxed_path());
        let config = Arc::new(GuiConfigState::new_load(&io).await.unwrap());

        // Save a windowed geometry; a restart reloads it from disk.
        save_snapshot(
            &config,
            &snapshot(false, false, Some((1280, 720)), Some((100.0, 50.0))),
        )
        .await;
        {
            let reloaded = GuiConfigState::new_load(&io).await.unwrap();
            let cfg = reloaded.get();
            assert!(!cfg.fullscreen);
            assert_eq!(cfg.window_size.width, 1280);
            assert_eq!(cfg.window_size.height, 720);
            assert_eq!(
                cfg.window_position,
                Some(WindowPosition { x: 100.0, y: 50.0 })
            );
        }

        // A fullscreen save keeps the size/position from before.
        save_snapshot(&config, &snapshot(false, true, None, None)).await;
        {
            let reloaded = GuiConfigState::new_load(&io).await.unwrap();
            let cfg = reloaded.get();
            assert!(cfg.fullscreen);
            assert_eq!(cfg.window_size.width, 1280);
            assert_eq!(
                cfg.window_position,
                Some(WindowPosition { x: 100.0, y: 50.0 })
            );
        }

        // A hidden/too-small snapshot is not saved; the state is unchanged.
        save_snapshot(&config, &snapshot(true, false, Some((10, 10)), None)).await;
        {
            let reloaded = GuiConfigState::new_load(&io).await.unwrap();
            let cfg = reloaded.get();
            assert!(cfg.fullscreen);
            assert_eq!(cfg.window_size.width, 1280);
        }
    }
}
