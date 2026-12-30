/*
 * Copyright (c) 2023 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! The error type shared between the core and the GUIs.
//!
//! The serde shape of [`RustError`] is a contract with the frontend:
//! `lib/errors.ts` discriminates on the `type` tag, and the `Localizable`
//! `id`/`args` are resolved against the JSON5 locale files.
//! Do not change the variant names, the tag, or the field names.

use log::error;
use serde::Serialize;
use vrc_get_vpm::environment::ProjectManagementError;
use vrc_get_vpm::unity_project::{
    AddPackageErr, MigrateUnityError, MigrateVpmError, ReinstalPackagesError, ResolvePackageErr,
};
use vrc_get_vpm::version::VersionRange;

/// Builds a [`RustError::Localizable`] error with an i18n key id and optional named arguments.
///
/// The `id` is resolved against the JSON5 locale files by the frontend.
#[macro_export]
macro_rules! localizable_error {
    ($id:literal $(,)?) => {
        $crate::error::RustError::Localizable(::std::boxed::Box::new($crate::error::LocalizableRustError {
            id: $id.to_string(),
            args: indexmap::IndexMap::new(),
        }))
    };

    ($id:literal, $($key:ident => $value:expr), * $(,)?) => {
        $crate::error::RustError::Localizable(::std::boxed::Box::new($crate::error::LocalizableRustError {
            id: $id.to_string(),
            args: indexmap::indexmap! {
                $(::std::stringify!($key).to_string() => $value.to_string()),*
            }
        }))
    };
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type")]
pub enum RustError {
    Unrecoverable {
        message: String,
    },
    #[allow(dead_code)]
    Localizable(Box<LocalizableRustError>),
    Handleable {
        message: String,
        body: HandleableRustError,
    },
}

#[derive(Debug, Clone, Serialize)]
pub struct LocalizableRustError {
    pub id: String,
    pub args: indexmap::IndexMap<String, String>,
}

/// Errors that is expected to be handled on the GUI side
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type")]
pub enum HandleableRustError {
    MissingDependencies {
        dependencies: Vec<(Box<str>, Box<str>)>,
    },
}

impl RustError {
    pub fn unrecoverable<T: std::error::Error>(value: T) -> Self {
        let message = Self::display_error(&value);
        error!("{message}");
        Self::Unrecoverable { message }
    }

    pub fn unrecoverable_str<T: Into<String>>(value: T) -> Self {
        let message = value.into();
        error!("{message}");
        Self::Unrecoverable { message }
    }

    pub fn handleable(message: String, body: HandleableRustError) -> Self {
        error!(gui_toast = false; "{message}");
        Self::Handleable { message, body }
    }

    // formats the error but with inner error message included
    fn display_error<T: std::error::Error>(e: T) -> String {
        let mut message = format!("{e}");

        let mut cur = e.source();
        while let Some(src) = cur {
            let src_msg = format!("{src}");

            if !message.contains(&src_msg) {
                message.push_str(": ");
                message.push_str(src_msg.as_str());
            }

            cur = src.source();
        }

        message
    }

    pub fn handleable_missing_dependencies(
        message: String,
        dependencies: Vec<(Box<str>, VersionRange)>,
    ) -> Self {
        Self::handleable(
            message,
            HandleableRustError::MissingDependencies {
                dependencies: dependencies
                    .into_iter()
                    .map(|(pkg, range)| (pkg, range.to_string().into()))
                    .collect(),
            },
        )
    }
}

macro_rules! impl_from_error {
    ($($error:ty),* $(,)?) => {
        $(
            impl From<$error> for RustError {
                fn from(value: $error) -> Self {
                    RustError::unrecoverable(value)
                }
            }
        )*
    };
}

impl_from_error!(
    std::io::Error,
    async_zip::error::ZipError,
    vrc_get_vpm::environment::AddRepositoryErr,
    vrc_get_vpm::unity_project::RemovePackageErr,
    ProjectManagementError,
    fs_extra::error::Error,
);

impl From<String> for RustError {
    fn from(value: String) -> Self {
        RustError::unrecoverable_str(value)
    }
}

impl From<crate::compressor::CompressError> for RustError {
    fn from(value: crate::compressor::CompressError) -> Self {
        match value {
            crate::compressor::CompressError::Io(e) => e.into(),
            crate::compressor::CompressError::Zip(e) => e.into(),
            crate::compressor::CompressError::TaskJoin(e) => RustError::unrecoverable(e),
            crate::compressor::CompressError::Semaphore(e) => RustError::unrecoverable(e),
        }
    }
}

impl From<crate::updater::Error> for RustError {
    fn from(value: crate::updater::Error) -> Self {
        error!(gui_toast = false; "updater error: {value}");
        Self::unrecoverable_str("failed to load the latest release")
    }
}

impl From<MigrateVpmError> for RustError {
    fn from(value: MigrateVpmError) -> Self {
        match value {
            MigrateVpmError::AddPackageErr(add_err) => add_err.into(),
            value => RustError::unrecoverable(value),
        }
    }
}

impl From<MigrateUnityError> for RustError {
    fn from(value: MigrateUnityError) -> Self {
        match value {
            MigrateUnityError::AddPackageErr(add_err) => add_err.into(),
            value => RustError::unrecoverable(value),
        }
    }
}

impl From<ReinstalPackagesError> for RustError {
    fn from(value: ReinstalPackagesError) -> Self {
        let message = value.to_string();
        match value {
            ReinstalPackagesError::DependenciesNotFound { dependencies } => {
                RustError::handleable_missing_dependencies(message, dependencies)
            }
            _ => RustError::unrecoverable(value),
        }
    }
}

impl From<AddPackageErr> for RustError {
    fn from(value: AddPackageErr) -> Self {
        let message = value.to_string();
        match value {
            AddPackageErr::DependenciesNotFound { dependencies } => {
                RustError::handleable_missing_dependencies(message, dependencies)
            }
            _ => RustError::unrecoverable(value),
        }
    }
}

impl From<ResolvePackageErr> for RustError {
    fn from(value: ResolvePackageErr) -> Self {
        let message = value.to_string();
        match value {
            ResolvePackageErr::DependenciesNotFound { dependencies } => {
                RustError::handleable_missing_dependencies(message, dependencies)
            }
            _ => RustError::unrecoverable(value),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The serde shape is the frontend contract: `lib/errors.ts` discriminates
    /// on `type`, and the generated `lib/bindings.ts` mirrors these variants.
    #[test]
    fn unrecoverable_error_serde_shape() {
        let error = RustError::unrecoverable_str("boom");
        assert_eq!(
            serde_json::to_string(&error).unwrap(),
            r#"{"type":"Unrecoverable","message":"boom"}"#
        );
    }

    #[test]
    fn localizable_error_serde_shape() {
        let error = localizable_error!("general:error:failed to create dir");
        assert_eq!(
            serde_json::to_string(&error).unwrap(),
            r#"{"type":"Localizable","id":"general:error:failed to create dir","args":{}}"#
        );

        let error = localizable_error!(
            "general:error:failed to create dir missing drive",
            err => "/some/path"
        );
        assert_eq!(
            serde_json::to_string(&error).unwrap(),
            r#"{"type":"Localizable","id":"general:error:failed to create dir missing drive","args":{"err":"/some/path"}}"#
        );
    }

    #[test]
    fn handleable_error_serde_shape() {
        let error = RustError::handleable_missing_dependencies(
            "missing dependencies".to_string(),
            vec![("some-package".into(), "1.0.0".parse().unwrap())],
        );
        let json = serde_json::to_value(&error).unwrap();
        assert_eq!(json["type"].as_str(), Some("Handleable"));
        assert_eq!(json["message"].as_str(), Some("missing dependencies"));
        assert_eq!(json["body"]["type"].as_str(), Some("MissingDependencies"));
        assert_eq!(
            json["body"]["dependencies"],
            serde_json::json!([["some-package", "1.0.0"]])
        );
    }
}
