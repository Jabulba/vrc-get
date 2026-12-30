/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! Incoming links and file opens use the same dialogs as manual imports.
//! Each batch keeps its arrival order. Consecutive files of one type share
//! a review, while independent opens always get their own confirmation.

use alcom_core::deep_link::DeepLinkInput;
use std::collections::VecDeque;
use std::path::PathBuf;
use url::Url;

pub(crate) enum Request {
    Repository(Url),
    Repositories(Vec<PathBuf>),
    Templates(Vec<PathBuf>),
}

#[derive(Default)]
pub(crate) struct Inbox(VecDeque<Request>);

impl Inbox {
    pub fn push_batch(&mut self, inputs: impl IntoIterator<Item = DeepLinkInput>) -> bool {
        let start = self.0.len();
        for input in inputs {
            let last = if self.0.len() > start {
                self.0.back_mut()
            } else {
                None
            };
            match (input, last) {
                (DeepLinkInput::RepositoriesFile(path), Some(Request::Repositories(files)))
                | (DeepLinkInput::TemplateFile(path), Some(Request::Templates(files))) => {
                    files.push(path)
                }
                (DeepLinkInput::Url(url), _) => self.0.push_back(Request::Repository(url)),
                (DeepLinkInput::RepositoriesFile(path), _) => {
                    self.0.push_back(Request::Repositories(vec![path]))
                }
                (DeepLinkInput::TemplateFile(path), _) => {
                    self.0.push_back(Request::Templates(vec![path]))
                }
            }
        }
        self.0.len() > start
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn next(&mut self) -> Option<Request> {
        self.0.pop_front()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_adjacent_files_within_one_open_only() {
        use DeepLinkInput::{RepositoriesFile, TemplateFile};
        let mut inbox = Inbox::default();
        inbox.push_batch([
            TemplateFile("a".into()),
            TemplateFile("b".into()),
            RepositoriesFile("c".into()),
            RepositoriesFile("d".into()),
            TemplateFile("e".into()),
        ]);
        inbox.push_batch([TemplateFile("f".into())]);
        assert_eq!(inbox.len(), 4);
        assert!(
            matches!(inbox.next(), Some(Request::Templates(files)) if files == [PathBuf::from("a"), PathBuf::from("b")])
        );
        assert!(
            matches!(inbox.next(), Some(Request::Repositories(files)) if files == [PathBuf::from("c"), PathBuf::from("d")])
        );
        assert!(
            matches!(inbox.next(), Some(Request::Templates(files)) if files == [PathBuf::from("e")])
        );
        assert!(
            matches!(inbox.next(), Some(Request::Templates(files)) if files == [PathBuf::from("f")])
        );
    }
}
