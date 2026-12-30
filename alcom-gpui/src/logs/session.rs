// SPDX-License-Identifier: MPL-2.0

//! The native viewer indexes the existing, append-only screen buffer. An
//! entry's position stays unique even for identical timestamps and messages.
use super::{LogLevel, LogScreen, message_first_line};
use gpui::{FocusHandle, FollowMode, ListAlignment, ListState, px};
use std::collections::{HashMap, HashSet};

pub(crate) const LEVELS: [LogLevel; 4] = [
    LogLevel::Info,
    LogLevel::Warn,
    LogLevel::Error,
    LogLevel::Debug,
];

pub(crate) struct Session {
    pub list: ListState,
    pub focus: Option<FocusHandle>,
    pub rows: Vec<usize>,
    pub query: String,
    levels: Vec<LogLevel>,
    counts: HashMap<LogLevel, usize>,
    scanned: usize,
    seen: usize,
    compact: bool,
    expanded: HashSet<usize>,
    folded_matches: HashSet<usize>,
}

impl Default for Session {
    fn default() -> Self {
        let list = ListState::new(0, ListAlignment::Top, px(100.));
        list.set_follow_mode(FollowMode::Tail);
        Self {
            list,
            focus: None,
            rows: Vec::new(),
            query: String::new(),
            levels: Vec::new(),
            counts: HashMap::new(),
            scanned: 0,
            seen: 0,
            compact: false,
            expanded: HashSet::new(),
            folded_matches: HashSet::new(),
        }
    }
}

impl Session {
    pub(super) fn follow(&mut self, follow: bool, len: usize) {
        self.seen = len;
        self.list.set_follow_mode(if follow {
            FollowMode::Tail
        } else {
            FollowMode::Normal
        });
    }

    pub fn count(&self, level: LogLevel) -> usize {
        self.counts.get(&level).copied().unwrap_or_default()
    }

    pub fn pending(&self) -> usize {
        self.rows.len() - self.rows.partition_point(|&i| i < self.seen)
    }

    pub fn is_expanded(&self, i: usize, message: &str) -> bool {
        self.expanded.contains(&i)
            || (!self.query.is_empty()
                && !self.folded_matches.contains(&i)
                && !message_first_line(message)
                    .to_lowercase()
                    .contains(&self.query))
    }

    pub fn toggle_details(&mut self, i: usize, message: &str) {
        if self.is_expanded(i, message) {
            self.expanded.remove(&i);
            self.folded_matches.insert(i);
        } else {
            self.folded_matches.remove(&i);
            self.expanded.insert(i);
        }
        if let Ok(row) = self.rows.binary_search(&i) {
            self.list.remeasure_items(row..row + 1);
        }
    }
}

impl LogScreen {
    pub(crate) fn sync_session(&mut self, compact: bool) {
        let s = &mut self.session;
        // GPUI stops following on an upward scroll. Ignore wheel motion
        // when the entire session already fits in the viewport.
        if self.auto_scroll && !s.list.is_following_tail() {
            self.auto_scroll = s.list.max_offset_for_scrollbar().y <= px(0.);
            s.follow(self.auto_scroll, s.scanned);
        }

        let query = self.search.to_lowercase();
        let rebuild = s.query != query || s.levels != self.levels;
        if rebuild {
            if s.query != query {
                s.folded_matches.clear();
                s.query = query;
            }
            s.levels.clone_from(&self.levels);
            s.scanned = 0;
            s.rows.clear();
            s.counts.clear();
        }
        let start = s.rows.len();
        for (i, entry) in self.entries.iter().enumerate().skip(s.scanned) {
            let level = entry.level();
            if !LEVELS.contains(&level)
                || (!s.query.is_empty() && !entry.message().to_lowercase().contains(&s.query))
            {
                continue;
            }
            // Keep each pill's count meaningful even while it is switched off.
            *s.counts.entry(level).or_default() += 1;
            if self.levels.contains(&level) {
                s.rows.push(i);
            }
        }
        s.scanned = self.entries.len();
        if self.auto_scroll {
            s.seen = s.scanned;
        }
        if rebuild {
            s.list
                .reset_with_uniform_height(s.rows.len(), px(if compact { 32. } else { 42. }));
        } else {
            if start < s.rows.len() {
                s.list.splice(start..start, s.rows.len() - start);
            }
            if compact != s.compact {
                s.list.remeasure();
            }
        }
        s.compact = compact;
    }

    pub(crate) fn toggle_details(&mut self, i: usize) {
        self.session.toggle_details(i, self.entries[i].message());
    }
}
