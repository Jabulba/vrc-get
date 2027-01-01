/*
 * Copyright (c) 2023 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! Track a launch until the editor exits or locks the project. Once Unity
//! holds the lock, the lock and editor window determine the project status.

use crate::unity_runtime::{BringUnityToFrontResult, UnityRuntimeCache};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

// Allow time for macOS signature verification. Only the OS launch request
// can time out. A running editor may take longer to acquire the project lock.
const UNITY_LAUNCH_TIMEOUT: Duration = Duration::from_secs(30);

enum Launching {
    Starting { id: LaunchId, started_at: Instant },
    Started(crate::os::LaunchedProcess),
}

/// A late response from an earlier launch must leave a retry alone.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LaunchId(u64);

#[derive(Clone)]
pub struct UnityProjectState {
    launching: Arc<Mutex<HashMap<PathBuf, Launching>>>,
    next_launch_id: Arc<AtomicU64>,
    runtime_cache: Arc<Mutex<dyn UnityRuntimeCache + Send>>,
}

impl UnityProjectState {
    pub fn new(runtime_cache: impl UnityRuntimeCache + 'static) -> Self {
        Self {
            launching: Arc::new(Mutex::new(HashMap::new())),
            next_launch_id: Arc::new(AtomicU64::new(0)),
            runtime_cache: Arc::new(Mutex::new(runtime_cache)),
        }
    }

    pub fn try_mark_starting(&self, project_path: impl Into<PathBuf>) -> Option<LaunchId> {
        self.try_mark_starting_at(project_path.into(), Instant::now())
    }

    pub fn is_launching(&self, project_path: &Path) -> bool {
        self.is_launching_at(project_path, Instant::now())
    }

    pub fn clear_launching(&self, project_path: &Path) {
        self.launching.lock().unwrap().remove(project_path);
    }

    pub fn clear_starting(&self, project_path: &Path, id: LaunchId) {
        let mut launching = self.launching.lock().unwrap();
        if is_starting(launching.get(project_path), id) {
            launching.remove(project_path);
        }
    }

    pub fn set_started(
        &self,
        project_path: &Path,
        id: LaunchId,
        process: crate::os::LaunchedProcess,
    ) {
        let mut launching = self.launching.lock().unwrap();
        if is_starting(launching.get(project_path), id) {
            launching.insert(project_path.to_owned(), Launching::Started(process));
        }
    }

    pub fn is_editor_ready(&self, project_path: &Path) -> bool {
        self.runtime_cache
            .lock()
            .unwrap()
            .is_editor_ready(project_path)
    }

    pub fn bring_unity_to_front(
        &self,
        project_path: &Path,
    ) -> std::io::Result<BringUnityToFrontResult> {
        self.runtime_cache
            .lock()
            .unwrap()
            .bring_unity_to_front(project_path)
    }

    fn try_mark_starting_at(&self, project_path: PathBuf, now: Instant) -> Option<LaunchId> {
        let mut launching = self.launching.lock().unwrap();
        remove_stale(&mut launching, now);

        if launching.contains_key(&project_path) {
            return None;
        }

        let id = LaunchId(self.next_launch_id.fetch_add(1, Ordering::Relaxed));
        launching.insert(
            project_path,
            Launching::Starting {
                id,
                started_at: now,
            },
        );
        drop(launching);
        self.invalidate_runtime_cache();
        Some(id)
    }

    fn is_launching_at(&self, project_path: &Path, now: Instant) -> bool {
        let mut launching = self.launching.lock().unwrap();
        remove_stale(&mut launching, now);
        launching.contains_key(project_path)
    }

    fn invalidate_runtime_cache(&self) {
        self.runtime_cache.lock().unwrap().invalidate();
    }
}

fn is_starting(launching: Option<&Launching>, id: LaunchId) -> bool {
    matches!(launching, Some(Launching::Starting { id: current, .. }) if *current == id)
}

fn remove_stale(launching: &mut HashMap<PathBuf, Launching>, now: Instant) {
    launching.retain(|_, launching| match launching {
        Launching::Starting { started_at, .. } => {
            now.duration_since(*started_at) < UNITY_LAUNCH_TIMEOUT
        }
        Launching::Started(process) => process.is_running(),
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    struct StubRuntimeCache;

    impl UnityRuntimeCache for StubRuntimeCache {
        fn is_editor_ready(&mut self, _project_path: &Path) -> bool {
            false
        }

        fn bring_unity_to_front(
            &mut self,
            _project_path: &Path,
        ) -> std::io::Result<BringUnityToFrontResult> {
            Ok(BringUnityToFrontResult::Unsupported)
        }

        fn invalidate(&mut self) {}
    }

    #[test]
    fn only_marks_a_project_launching_once() {
        let state = UnityProjectState::new(StubRuntimeCache);
        let project = PathBuf::from("project");

        assert!(state.try_mark_starting(project.clone()).is_some());
        assert!(state.try_mark_starting(project).is_none());
    }

    #[test]
    fn clearing_allows_a_project_to_be_marked_again() {
        let state = UnityProjectState::new(StubRuntimeCache);
        let project = PathBuf::from("project");

        assert!(state.try_mark_starting(project.clone()).is_some());
        state.clear_launching(&project);

        assert!(state.try_mark_starting(project).is_some());
    }

    #[test]
    fn a_pending_launch_times_out_after_thirty_seconds() {
        let state = UnityProjectState::new(StubRuntimeCache);
        let project = PathBuf::from("project");
        let started_at = Instant::now();

        assert!(
            state
                .try_mark_starting_at(project.clone(), started_at)
                .is_some()
        );
        assert!(state.is_launching_at(&project, started_at + Duration::from_millis(29_999)));
        assert!(!state.is_launching_at(&project, started_at + Duration::from_secs(30)));
    }

    #[test]
    fn late_launch_does_not_clear_later_launch() {
        let state = UnityProjectState::new(StubRuntimeCache);
        let project = PathBuf::from("project");
        let started_at = Instant::now();

        let first = state
            .try_mark_starting_at(project.clone(), started_at)
            .unwrap();
        let later_at = started_at + UNITY_LAUNCH_TIMEOUT;
        let second = state
            .try_mark_starting_at(project.clone(), later_at)
            .unwrap();
        state.clear_starting(&project, first);

        assert!(state.is_launching_at(&project, later_at));
        state.clear_starting(&project, second);
        assert!(!state.is_launching_at(&project, later_at));
    }
}
