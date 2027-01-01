/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was distributed under the License.
 */

//! Logs start with the process log buffer and append new entries while open.
//! The session tracks visible rows, expanded messages and scroll position.

pub(crate) mod session;

#[cfg(test)]
mod tests;

use crate::app::AppEnv;
use crate::background::{CancelToken, TaskEvent, spawn_task_with_wake, task_result};
use alcom_core::error::RustError;
use alcom_core::logging::{LogEntry, LogLevel, get_log_entries};
use gpui::FocusHandle;
use std::collections::VecDeque;
use std::path::Path;
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

/// One in-flight level write awaiting its outcome: the old mutation's
/// `onMutate` snapshot, read back by its `onError` rollback.
struct PendingWrite {
    /// The level list as it stood before the toggle (the rollback value).
    previous: Vec<LogLevel>,
    rx: UnboundedReceiver<TaskEvent<(), ()>>,
}

/// The `/log` screen: a navbar (search, the level filter, the log
/// directory, the auto-scroll toggle) above the entries table.
pub struct LogScreen {
    env: AppEnv,

    // The list state: the old query's snapshot plus the live append.
    entries: Vec<LogEntry>,
    /// The level filter (`environmentLogsLevel`).
    levels: Vec<LogLevel>,
    /// The search query (`useSearch`).
    search: String,
    pub(crate) search_fh: Option<FocusHandle>,

    // The background writes, the settings screen's drain pattern.
    writes: VecDeque<PendingWrite>,
    misc_rx: Vec<UnboundedReceiver<TaskEvent<(), ()>>>,
    last_write: Option<tokio::task::JoinHandle<()>>,
    pub(crate) changed: std::sync::Arc<tokio::sync::Notify>,
    pub(crate) listener: Option<gpui::Task<()>>,
    pub(crate) session: session::Session,

    // The auto-scroll toggle: the old sessionStorage's in-memory
    // replacement (the fallback `true`).
    auto_scroll: bool,
}

impl LogScreen {
    /// Builds the screen from the environment, mirroring the old mount:
    /// the entry snapshot, the config's level list, an empty search, and
    /// the auto-scroll fallback.
    pub fn new(env: AppEnv) -> Self {
        Self::with_entries(env, get_log_entries())
    }

    fn with_entries(env: AppEnv, entries: Vec<LogEntry>) -> Self {
        Self {
            entries,
            levels: env.config.get().logs_level.clone(),
            search: String::new(),
            search_fh: None,
            writes: VecDeque::new(),
            misc_rx: Vec::new(),
            last_write: None,
            changed: Default::default(),
            listener: None,
            session: Default::default(),
            auto_scroll: true,
            env,
        }
    }

    pub(crate) fn saving_levels(&self) -> bool {
        !self.writes.is_empty()
    }

    /// Keep only the filter edits and their completion listener. Release
    /// the log snapshot and reset the search and scroll state on exit.
    pub(crate) fn pending_edits(self) -> Option<Box<Self>> {
        self.saving_levels().then(|| {
            Box::new(Self {
                levels: self.levels,
                writes: self.writes,
                last_write: self.last_write,
                changed: self.changed,
                listener: self.listener,
                ..Self::with_entries(self.env, Vec::new())
            })
        })
    }

    pub(crate) fn reopen(mut self) -> Self {
        self.entries = get_log_entries();
        self
    }

    /// Start a new session with a fixed log buffer.
    #[cfg(test)]
    pub(crate) fn seed_for_capture(&mut self, entries: Vec<LogEntry>, levels: Vec<LogLevel>) {
        self.entries = entries;
        self.levels = levels;
        self.search = String::new();
        self.auto_scroll = true;
        self.search_fh = None;
        self.writes.clear();
        self.misc_rx.clear();
        self.session = Default::default();
    }

    /// The live append (`useTauriListen("log")`): the entry joins the
    /// list while the screen is open.
    pub fn append(&mut self, entry: LogEntry) {
        self.entries.push(entry);
    }

    pub fn search(&self) -> &str {
        &self.search
    }

    pub fn set_search(&mut self, query: &str) {
        if self.search != query {
            self.search = query.to_string();
        }
    }

    pub fn levels(&self) -> &[LogLevel] {
        &self.levels
    }

    pub fn entries(&self) -> &[LogEntry] {
        &self.entries
    }

    pub fn auto_scroll(&self) -> bool {
        self.auto_scroll
    }

    pub fn toggle_auto_scroll(&mut self) {
        self.auto_scroll = !self.auto_scroll;
        self.session.follow(self.auto_scroll, self.entries.len());
    }

    /// The old `LogLevelMenuItem`'s `onChange` plus the mutation: toggle
    /// the level optimistically and persist the new list (the old
    /// `useUpdateEnvironment` call).
    pub fn toggle_level(&mut self, level: LogLevel) {
        self.set_levels(toggled_levels(&self.levels, level));
    }

    pub(crate) fn set_levels(&mut self, new_levels: Vec<LogLevel>) {
        if new_levels == self.levels {
            return;
        }
        let previous = std::mem::replace(&mut self.levels, new_levels.clone());
        self.spawn_write(previous, new_levels);
    }

    fn spawn_write(&mut self, previous: Vec<LogLevel>, levels: Vec<LogLevel>) {
        let config = self.env.config.clone();
        // The pills can be clicked in quick succession. Commit snapshots in
        // click order even if Tokio schedules the newest worker first.
        let prior = self.last_write.take();
        let future = async move {
            if let Some(prior) = prior {
                let _ = prior.await;
            }
            let mut guard = config.load_mut().await?;
            guard.logs_level = levels;
            guard.save().await?;
            Ok(())
        };
        let (tx, rx) = unbounded_channel();
        let cancel = CancelToken::new();
        let changed = self.changed.clone();
        self.last_write = Some(
            spawn_task_with_wake(&self.env.tokio, &tx, &cancel, future, move || {
                changed.notify_one()
            })
            .into_join_handle(),
        );
        self.writes.push_back(PendingWrite { previous, rx });
    }

    /// The old "Log Directory" button: `utilOpen(vpmHome/vrc-get/
    /// gui-logs, ErrorIfNotExists)`. The old `onClick` never catches, so a
    /// failure logs instead of throwing a toast.
    pub fn open_logs_folder(&mut self) {
        let path = self.env.io.resolve(Path::new("vrc-get/gui-logs"));
        let future = async move {
            if !path.exists() {
                return Err(RustError::unrecoverable_str("Path does not exist"));
            }
            alcom_core::os::open_that(path.as_os_str())?;
            Ok(())
        };
        let (tx, rx) = unbounded_channel();
        let cancel = CancelToken::new();
        let changed = self.changed.clone();
        spawn_task_with_wake(&self.env.tokio, &tx, &cancel, future, move || {
            changed.notify_one()
        });
        self.misc_rx.push(rx);
    }

    /// Drains the operation channels into the thrown errors, the
    /// settings screen's drain pattern; the root view calls it per frame.
    /// The screen carries no effect enum of its own (ADR-0002): a failed
    /// level write is the drain's whole payload, applied at the root
    /// through the shared thrown-error classification.
    pub fn drain(&mut self) -> Vec<RustError> {
        let mut errors = Vec::new();

        // The level writes: a failure rolls the optimistic list back and
        // throws (the old `onError`); success settles silently (the old
        // `onSettled` reload reads the persisted value back).
        while let Some(write) = self.writes.front_mut() {
            let Some(result) =
                task_result(&mut write.rx, "The log filter writer stopped before saving")
            else {
                break;
            };
            let previous = self.writes.pop_front().unwrap().previous;
            if let Err(err) = result {
                log::error!("the log-level write failed: {err:?}");
                if let Some(next) = self.writes.front_mut() {
                    next.previous = previous;
                } else {
                    self.levels = previous;
                }
                errors.push(err);
            }
        }

        // The log-directory opens: a failure logs only (the old
        // unhandled rejection), never a toast.
        self.misc_rx.retain_mut(|rx| {
            let Some(result) = task_result(rx, "Opening the log folder stopped unexpectedly")
            else {
                return true;
            };
            if let Err(err) = result {
                log::error!("opening the log folder failed: {err:?}");
            }
            false
        });

        errors
    }
}

/// The level's display name: the TypeScript enum variant, which is what
/// the old table and menu render (`log.level` verbatim) — not the
/// file-log `Display`.
pub fn level_name(level: LogLevel) -> &'static str {
    match level {
        LogLevel::Error => "Error",
        LogLevel::Warn => "Warn",
        LogLevel::Info => "Info",
        LogLevel::Debug => "Debug",
        LogLevel::Trace => "Trace",
    }
}

pub(crate) fn localized_level(level: LogLevel, lang: crate::i18n::Language) -> &'static str {
    match level {
        LogLevel::Error => lang.ui("logs.error"),
        LogLevel::Warn => lang.ui("logs.warn"),
        LogLevel::Info => lang.ui("logs.info"),
        LogLevel::Debug => lang.ui("logs.debug"),
        LogLevel::Trace => lang.ui("logs.trace"),
    }
}

/// The old `LogLevelMenuItem`'s `onChange` computation: remove when
/// selected, append when not.
pub fn toggled_levels(levels: &[LogLevel], level: LogLevel) -> Vec<LogLevel> {
    let mut next = levels.to_vec();
    if let Some(position) = next.iter().position(|candidate| *candidate == level) {
        next.remove(position);
    } else {
        next.push(level);
    }
    next
}

/// The old `isLong`: three or more lines collapse into a `details`.
pub fn message_is_long(message: &str) -> bool {
    message.split('\n').nth(2).is_some()
}

/// The old summary's first line (`split("\n").splice(0, 1).join("\n")`).
pub fn message_first_line(message: &str) -> &str {
    message.split('\n').next().unwrap_or("")
}

pub(crate) fn timestamp(entry: &LogEntry) -> String {
    entry
        .time()
        .strftime("%Y-%m-%dT%H:%M:%S%.6f%:z")
        .to_string()
}
