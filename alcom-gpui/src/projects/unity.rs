/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! The Open Unity pipeline (ticket #013), ported from the old UI:
//!
//! * the status decision table — `project_unity_status` in
//!   `vrc-get-gui/src/commands/project.rs`;
//! * the installation search — `findUnityToOpen` in `lib/open-unity.tsx`;
//! * the button state machine — `OpenUnityButton.tsx`;
//! * the launch — `project_open_unity` + `launchUnity`;
//! * the bring-to-front result mapping — `OpenUnityButton.tsx`'s
//!   `bringUnityToFront`.
//!
//! The pure decision functions sit at the top so the interaction contracts
//! in [`crate::projects_view`] (and this module's tests) can pin them
//! without a window; the runtime helpers below adapt them to the core's
//! OS and state seams.

use alcom_core::error::RustError;
use alcom_core::os::{self, BringUnityToFrontResult, StartOptions};
use alcom_core::state::UnityProjectState;
use std::ffi::OsStr;
use std::path::Path;

use crate::app::AppEnv;
use crate::widgets::toast::ToastKind;

/// The Unity editor's run state for one project — the old UI's
/// `TauriUnityProjectStatusKind`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnityStatusKind {
    /// Not running and not opening.
    Closed,
    /// Launching, or running but not yet ready.
    Opening,
    /// Running and ready.
    Open,
}

/// One project's Unity status plus whether the platform can bring its
/// window to the front — the old UI's `TauriUnityProjectStatus`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnityStatusInfo {
    /// The run state.
    pub kind: UnityStatusKind,
    /// Whether an Open status can be brought to front (platform support).
    pub can_bring_to_front: bool,
}

/// One Unity installation the open-Unity flow resolved to — the old UI's
/// tuple shape as named fields. The core's `unity_paths` stays
/// `(path, version, from_hub)` tuples; [`find_unity_to_open`] converts at
/// its boundary.
#[derive(Clone, Debug)]
pub struct UnityInstallation {
    /// The installation directory.
    pub path: String,
    /// The Unity version string.
    pub version: String,
    /// Whether the installation was loaded from Unity Hub.
    pub from_hub: bool,
}

/// The Unity installations an open request resolved to — the old UI's
/// `FoundUnity`.
#[derive(Clone, Debug)]
pub enum FoundUnity {
    /// Installations whose version matches the project's exactly.
    Exact {
        /// The matching installations.
        installations: Vec<UnityInstallation>,
    },
    /// No exact match, but the China/international alternative is installed.
    Alternative {
        /// The alternative version string that was found.
        alternative_version: String,
        /// The alternative's installations.
        installations: Vec<UnityInstallation>,
    },
}

/// What the Open Unity button does on click, and how it renders — the old
/// UI's `OpenUnityButton.tsx` state machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenUnityButtonAction {
    /// No status yet or Closed: the plain "Open Unity" action.
    Open,
    /// Opening: the button is disabled and shows the spin label.
    Opening,
    /// Open on a supporting platform: "Bring To Front".
    BringToFront,
    /// Open without platform support: "Already Open" (disabled).
    AlreadyOpen,
}

/// The in-flight open-Unity flow the dialogs and the launch step share:
/// what was resolved for the project (the candidate installations and its
/// saved selection) while a dialog decides the final launch.
#[derive(Clone, Debug)]
pub struct UnityFlow {
    /// The project directory being opened.
    pub project_path: String,
    /// The project's saved Unity selection (`projectGetUnityPath`); the
    /// launch prefers it among the candidates.
    pub selected_path: Option<String>,
    /// The candidate installations.
    pub installations: Vec<UnityInstallation>,
    /// The version string the project requested.
    pub expected_version: String,
}

/// The status decision table — `project_unity_status`. `detect_ready` is the
/// platform's `CAN_DETECT_UNITY_EDITOR_READY`; `can_bring_supported` is
/// `can_bring_unity_to_front()`. The caller supplies the runtime flags and
/// the two platform constants; the table is pure.
pub fn unity_status_from_flags(
    is_running: bool,
    is_opening: bool,
    editor_cache_ready: bool,
    detect_ready: bool,
    can_bring_supported: bool,
) -> UnityStatusInfo {
    let editor_ready = if !is_running {
        false
    } else if !detect_ready {
        true
    } else {
        editor_cache_ready
    };
    let launch_opening = !is_running && is_opening;
    let kind = if editor_ready {
        UnityStatusKind::Open
    } else if launch_opening || is_running {
        UnityStatusKind::Opening
    } else {
        UnityStatusKind::Closed
    };
    UnityStatusInfo {
        kind,
        can_bring_to_front: kind == UnityStatusKind::Open && can_bring_supported,
    }
}

/// The China-version alternative of a Unity version string —
/// `findUnityToOpen`'s `alternativeVersion`: an international version gets a
/// `c1` suffix, a China version has its trailing `cN` stripped. An
/// unparseable version counts as having no China increment (the old
/// `parseUnityVersion(v)?.chinaIncrement == null`).
pub fn alternative_unity_version(version: &str) -> String {
    let has_china_increment = match vrc_get_vpm::version::UnityVersion::parse(version) {
        Some(parsed) => parsed.china_increment().is_some(),
        None => false,
    };
    if has_china_increment {
        strip_china_suffix(version)
    } else {
        format!("{version}c1")
    }
}

/// Removes a trailing `cN` (the `/c\d+$/` strip), leaving the string
/// unchanged when it does not end that way.
fn strip_china_suffix(version: &str) -> String {
    let bytes = version.as_bytes();
    let mut end = bytes.len();
    while end > 0 && bytes[end - 1].is_ascii_digit() {
        end -= 1;
    }
    if end > 0 && bytes[end - 1] == b'c' && end < bytes.len() {
        version[..end - 1].to_string()
    } else {
        version.to_string()
    }
}

/// The installation search — `findUnityToOpen`: exact version matches first;
/// otherwise the China/international alternative.
pub fn find_unity_to_open(
    installations: &[(String, String, bool)],
    unity_version: &str,
) -> Option<FoundUnity> {
    let exact: Vec<UnityInstallation> = installations
        .iter()
        .filter(|(_path, version, _hub)| version == unity_version)
        .map(|(path, version, from_hub)| UnityInstallation {
            path: path.clone(),
            version: version.clone(),
            from_hub: *from_hub,
        })
        .collect();
    if !exact.is_empty() {
        return Some(FoundUnity::Exact {
            installations: exact,
        });
    }

    let alternative_version = alternative_unity_version(unity_version);
    let alternative: Vec<UnityInstallation> = installations
        .iter()
        .filter(|(_path, version, _hub)| version == &alternative_version)
        .map(|(path, version, from_hub)| UnityInstallation {
            path: path.clone(),
            version: version.clone(),
            from_hub: *from_hub,
        })
        .collect();
    if !alternative.is_empty() {
        return Some(FoundUnity::Alternative {
            alternative_version,
            installations: alternative,
        });
    }

    None
}

/// The Open Unity button state machine — `OpenUnityButton.tsx`. `None` (the
/// first poll has not landed) and Closed both render the plain Open action.
pub fn open_unity_button_action(status: Option<&UnityStatusInfo>) -> OpenUnityButtonAction {
    match status {
        None => OpenUnityButtonAction::Open,
        Some(info) => match info.kind {
            UnityStatusKind::Closed => OpenUnityButtonAction::Open,
            UnityStatusKind::Opening => OpenUnityButtonAction::Opening,
            UnityStatusKind::Open => {
                if info.can_bring_to_front {
                    OpenUnityButtonAction::BringToFront
                } else {
                    OpenUnityButtonAction::AlreadyOpen
                }
            }
        },
    }
}

/// Maps a bring-to-front result to `(refocus_app_window, toast)` —
/// `OpenUnityButton.tsx`'s `bringUnityToFront`. Only a failed activation
/// re-focuses the app window; `BroughtToFront` is a no-op.
pub fn map_bring_to_front_result(
    result: BringUnityToFrontResult,
) -> (bool, Option<(ToastKind, &'static str)>) {
    match result {
        BringUnityToFrontResult::BroughtToFront => (false, None),
        BringUnityToFrontResult::FailedToBringToFront => (
            true,
            Some((
                ToastKind::Normal,
                "projects:toast:bring unity to front failed",
            )),
        ),
        BringUnityToFrontResult::WindowNotFound => (
            false,
            Some((ToastKind::Error, "projects:toast:unity window not found")),
        ),
        BringUnityToFrontResult::Unsupported => (
            false,
            Some((
                ToastKind::Error,
                "projects:toast:bring unity to front unsupported",
            )),
        ),
    }
}

/// The launch arguments — `project_open_unity`: `-projectPath <path>` plus
/// the project's custom arguments, falling back to the config default and
/// then the (empty) core `DEFAULT_UNITY_ARGUMENTS`.
pub fn launch_unity_args(
    custom: Option<&[String]>,
    config_default: Option<&[String]>,
    project_path: &str,
) -> Vec<String> {
    let mut args = vec!["-projectPath".to_string(), project_path.to_string()];
    // `custom.or(config.default_unity_arguments)`; the core default is empty,
    // so a None here adds nothing (mirrors `DEFAULT_UNITY_ARGUMENTS = &[]`).
    if let Some(extra) = custom.or(config_default) {
        args.extend(extra.iter().cloned());
    }
    args
}

/// Whether the Unity editor holds the project's lock file — the old
/// `is_unity_running`.
pub fn is_unity_running(project_path: &Path) -> bool {
    os::is_locked(&project_path.join("Temp/UnityLockfile")).unwrap_or(false)
}

/// One project's live Unity status — the old `project_unity_status`.
pub fn unity_status_info(unity_state: &UnityProjectState, project_path: &Path) -> UnityStatusInfo {
    let is_running = is_unity_running(project_path);
    if is_running {
        unity_state.clear_launching(project_path);
    }
    unity_status_from_flags(
        is_running,
        !is_running && unity_state.is_launching(project_path),
        unity_state.is_editor_ready(project_path),
        os::CAN_DETECT_UNITY_EDITOR_READY,
        os::can_bring_unity_to_front(),
    )
}

/// The dependency check — the old `checkUnityDependencies`
/// (`unity-dependency.tsx:44`): a failing check is treated as nothing
/// missing (the core logs the failures), so the check itself never blocks
/// opening Unity. A found missing dependency goes back to the caller,
/// which opens the fix-up dialog
/// ([`crate::projects::unity_dependency`]).
///
/// `batch_mode` mirrors the old UI's `batchMode` argument (#027): the
/// migration flow passes `true` — the `confirmUnityDependencies` call in
/// `-unity-migration.tsx` — because Unity runs with `-batchmode` there; the
/// ordinary launch keeps the old default `false` (`launchUnity` in
/// `open-unity.tsx`). The Rosetta skip batch mode voids lives in core's
/// `rosetta_check_skippable`.
pub async fn check_dependencies(
    env: &AppEnv,
    unity_path: &str,
    unity_version: Option<&str>,
    batch_mode: bool,
) -> Option<alcom_core::unity_dependency::MissingUnityDependency> {
    let version = unity_version.and_then(vrc_get_vpm::version::UnityVersion::parse);
    let config = env.config.get();
    alcom_core::unity_dependency::check(
        Path::new(unity_path),
        version,
        batch_mode,
        config.libxml2_missing_action,
        &os::UnityDependencyOs,
    )
    .await
}

/// Launches Unity for a project — the old `project_open_unity`. Returns
/// `Ok(false)` when the editor is already running or the opening mark was
/// already taken, `Err` for a localizable failure (a noexec filesystem), and
/// `Ok(true)` once the launch is spawned.
pub async fn open_unity_core(
    env: &AppEnv,
    project_path: &str,
    unity_path: &str,
) -> Result<bool, RustError> {
    let project_path_ref = Path::new(project_path);
    if is_unity_running(project_path_ref) {
        return Ok(false);
    }

    // A noexec filesystem breaks Unity's native plugins (shader compilation).
    for subdir in ["Assets", "Packages", "Library"] {
        if os::is_noexec(&project_path_ref.join(subdir)) {
            return Err(alcom_core::localizable_error!(
                "projects:error:noexec filesystem"
            ));
        }
    }

    let custom_args =
        alcom_core::operations::project::get_custom_unity_args(&env.io, project_path.to_string())
            .await?;
    alcom_core::operations::update_project_last_modified(&env.io, project_path_ref).await;

    let unity_state = env.unity_state.clone();
    let Some(launch_id) = unity_state.try_mark_starting(project_path_ref) else {
        return Ok(false);
    };
    if is_unity_running(project_path_ref) {
        unity_state.clear_starting(project_path_ref, launch_id);
        return Ok(false);
    }

    let config = env.config.get();
    let args = launch_unity_args(
        custom_args.as_deref(),
        config.default_unity_arguments.as_deref(),
        project_path,
    );
    let unity_path = unity_path.to_string();
    let project_path_key = project_path_ref.to_path_buf();
    env.tokio.spawn(async move {
        let start_options = unity_start_options(&config).await;
        let os_args: Vec<&OsStr> = args.iter().map(|arg| arg.as_ref()).collect();
        match os::start_command(
            OsStr::new("Unity"),
            OsStr::new(&unity_path),
            &os_args,
            &start_options,
        )
        .await
        {
            Ok(process) => unity_state.set_started(&project_path_key, launch_id, process),
            Err(err) => {
                unity_state.clear_starting(&project_path_key, launch_id);
                log::error!("Launching Unity: {err}");
            }
        }
    });

    Ok(true)
}

/// The launch environment — `unity_start_options`: the bundled-libxml2
/// library directory (Linux) plus the configured Unity environment
/// variables. Shared by the open-Unity launch and the migration's
/// `call_unity_for_migration` (ticket #015), which must launch Unity with
/// the same environment as the old UI.
pub async fn unity_start_options(config: &alcom_core::config::GuiConfig) -> StartOptions {
    StartOptions {
        #[cfg(target_os = "linux")]
        library_dir: alcom_core::unity_dependency::libxml2_library_dir_for_launch(
            config.libxml2_missing_action,
            &os::UnityDependencyOs,
        )
        .await,
        env: config
            .unity_environment_variables
            .iter()
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widgets::toast::ToastKind;

    /// The China-version alternative of a Unity version string: an
    /// international version gets a `c1` suffix, a China version has its
    /// `cN` suffix stripped — `findUnityToOpen`'s `alternativeVersion`.
    #[test]
    fn alternative_unity_version_rules() {
        assert_eq!(alternative_unity_version("2022.3.62f1"), "2022.3.62f1c1");
        assert_eq!(alternative_unity_version("2022.3.62f1c1"), "2022.3.62f1");
        assert_eq!(alternative_unity_version("2022.3.62f1c2"), "2022.3.62f1");
        // An unparseable version has no China increment, so the `c1`
        // suffix applies (the old `parseUnityVersion(v)?.chinaIncrement ==
        // null` treats a parse failure as "no increment").
        assert_eq!(
            alternative_unity_version("not-a-version"),
            "not-a-versionc1"
        );
    }

    /// The installation search: exact version matches first; otherwise the
    /// China/international alternative — `findUnityToOpen`. The alternative
    /// only resolves when it is actually installed; anything else is a
    /// miss (the old UI's `null`).
    #[test]
    fn find_unity_to_open_finds_exact_then_alternative() {
        let installations = vec![
            (
                "/opt/unity/2019.4.31f1".to_string(),
                "2019.4.31f1".to_string(),
                true,
            ),
            (
                "/opt/unity/2022.3.62f1".to_string(),
                "2022.3.62f1".to_string(),
                true,
            ),
            (
                "/opt/unity/2022.3.62f1c1".to_string(),
                "2022.3.62f1c1".to_string(),
                true,
            ),
        ];

        // Exact match wins over the China alternative.
        match find_unity_to_open(&installations, "2022.3.62f1") {
            Some(FoundUnity::Exact {
                installations: found,
            }) => {
                assert_eq!(found.len(), 1);
                assert_eq!(found[0].path, "/opt/unity/2022.3.62f1");
            }
            other => panic!("expected an exact match, got {other:?}"),
        }

        // A China request whose China version is installed is an exact
        // match too — the alternative branch only runs on a miss.
        match find_unity_to_open(&installations, "2022.3.62f1c1") {
            Some(FoundUnity::Exact {
                installations: found,
            }) => {
                assert_eq!(found.len(), 1);
                assert_eq!(found[0].path, "/opt/unity/2022.3.62f1c1");
            }
            other => panic!("expected an exact match, got {other:?}"),
        }

        // The China alternative of an international request (only the
        // China version is installed).
        let china_only = vec![(
            "/opt/unity/2022.3.62f1c1".to_string(),
            "2022.3.62f1c1".to_string(),
            true,
        )];
        match find_unity_to_open(&china_only, "2022.3.62f1") {
            Some(FoundUnity::Alternative {
                alternative_version,
                installations: found,
            }) => {
                assert_eq!(alternative_version, "2022.3.62f1c1");
                assert_eq!(found.len(), 1);
            }
            other => panic!("expected the China alternative, got {other:?}"),
        }

        // A China request falls back to the international version.
        let international_only = vec![(
            "/opt/unity/2022.3.62f1".to_string(),
            "2022.3.62f1".to_string(),
            true,
        )];
        match find_unity_to_open(&international_only, "2022.3.62f1c1") {
            Some(FoundUnity::Alternative {
                alternative_version,
                installations: found,
            }) => {
                assert_eq!(alternative_version, "2022.3.62f1");
                assert_eq!(found.len(), 1);
            }
            other => panic!("expected the international alternative, got {other:?}"),
        }

        // Neither exact nor alternative installed: nothing found.
        assert!(find_unity_to_open(&installations, "2019.4.31f1x9").is_none());
        // Nothing installed, nothing found.
        assert!(find_unity_to_open(&[], "2022.3.62f1").is_none());
    }

    #[test]
    fn the_project_lock_takes_over_from_the_launch() {
        let project = tempfile::tempdir().unwrap();
        let temp = project.path().join("Temp");
        std::fs::create_dir(&temp).unwrap();
        let state = UnityProjectState::new(os::UnityRuntimeCache::new());
        let status = || unity_status_info(&state, project.path()).kind;
        assert!(state.try_mark_starting(project.path()).is_some());
        assert_eq!(status(), UnityStatusKind::Opening);

        let lock = std::fs::File::create(temp.join("UnityLockfile")).unwrap();
        lock.try_lock().unwrap();
        assert_ne!(status(), UnityStatusKind::Closed);
        drop(lock);
        assert_eq!(status(), UnityStatusKind::Closed);
        assert!(state.try_mark_starting(project.path()).is_some());
    }

    /// The Unity status decision table — `project_unity_status`: the editor
    /// is ready once it runs (a platform that cannot detect readiness
    /// assumes so), an opening mark reads as Opening, and `can_bring_to_front`
    /// only applies to an Open status on a supporting platform.
    #[test]
    fn unity_status_decision_table() {
        // Not running, not opening: Closed.
        let status = unity_status_from_flags(false, false, false, true, true);
        assert_eq!(status.kind, UnityStatusKind::Closed);
        assert!(!status.can_bring_to_front);

        // Not running but marked opening: Opening.
        let status = unity_status_from_flags(false, true, false, true, true);
        assert_eq!(status.kind, UnityStatusKind::Opening);
        assert!(!status.can_bring_to_front);

        // Running on a platform that cannot detect editor readiness: the
        // editor is assumed ready — Open (the cold cache is ignored).
        let status = unity_status_from_flags(true, false, false, false, true);
        assert_eq!(status.kind, UnityStatusKind::Open);
        assert!(status.can_bring_to_front);

        // Running with detection on and a cold cache: not ready reads as
        // Opening (the old `launch_opening || is_running` branch).
        let status = unity_status_from_flags(true, false, false, true, true);
        assert_eq!(status.kind, UnityStatusKind::Opening);

        // Running with detection on and a warm cache: Open.
        let status = unity_status_from_flags(true, false, true, true, true);
        assert_eq!(status.kind, UnityStatusKind::Open);
        assert!(status.can_bring_to_front);

        // Open without platform support cannot come to front.
        let status = unity_status_from_flags(true, false, true, true, false);
        assert_eq!(status.kind, UnityStatusKind::Open);
        assert!(!status.can_bring_to_front);
    }

    /// The Open Unity button state machine — `OpenUnityButton.tsx`: the
    /// status decides the label, the action, and the disabled state.
    #[test]
    fn open_unity_button_state_machine() {
        // No status yet (the first poll has not landed) and Closed both
        // render the plain Open Unity action.
        assert!(matches!(
            open_unity_button_action(None),
            OpenUnityButtonAction::Open
        ));
        assert!(matches!(
            open_unity_button_action(Some(&closed_status())),
            OpenUnityButtonAction::Open
        ));
        // Opening disables the button (the spin label).
        assert!(matches!(
            open_unity_button_action(Some(&UnityStatusInfo {
                kind: UnityStatusKind::Opening,
                can_bring_to_front: false,
            })),
            OpenUnityButtonAction::Opening
        ));
        // Open splits on platform support.
        assert!(matches!(
            open_unity_button_action(Some(&UnityStatusInfo {
                kind: UnityStatusKind::Open,
                can_bring_to_front: true,
            })),
            OpenUnityButtonAction::BringToFront
        ));
        assert!(matches!(
            open_unity_button_action(Some(&UnityStatusInfo {
                kind: UnityStatusKind::Open,
                can_bring_to_front: false,
            })),
            OpenUnityButtonAction::AlreadyOpen
        ));
    }

    fn closed_status() -> UnityStatusInfo {
        UnityStatusInfo {
            kind: UnityStatusKind::Closed,
            can_bring_to_front: false,
        }
    }

    /// The bring-to-front result mapping — `OpenUnityButton.tsx`'s
    /// `bringUnityToFront`: only a failed activation re-focuses the app
    /// window; the toasts carry the old UI's kinds and keys.
    #[test]
    fn bring_to_front_result_mapping() {
        let (focus, toast) = map_bring_to_front_result(BringUnityToFrontResult::BroughtToFront);
        assert!(!focus);
        assert!(toast.is_none());

        let (focus, toast) =
            map_bring_to_front_result(BringUnityToFrontResult::FailedToBringToFront);
        assert!(focus, "a failed activation re-focuses the app window");
        let (kind, key) = toast.unwrap();
        assert_eq!(kind, ToastKind::Normal);
        assert_eq!(key, "projects:toast:bring unity to front failed");

        let (focus, toast) = map_bring_to_front_result(BringUnityToFrontResult::WindowNotFound);
        assert!(!focus);
        let (kind, key) = toast.unwrap();
        assert_eq!(kind, ToastKind::Error);
        assert_eq!(key, "projects:toast:unity window not found");

        let (focus, toast) = map_bring_to_front_result(BringUnityToFrontResult::Unsupported);
        assert!(!focus);
        let (kind, key) = toast.unwrap();
        assert_eq!(kind, ToastKind::Error);
        assert_eq!(key, "projects:toast:bring unity to front unsupported");
    }

    /// The launch arguments: `-projectPath <path>` plus the project's custom
    /// arguments, falling back to the config default (itself falling back to
    /// the empty core default) — `project_open_unity`.
    #[test]
    fn launch_unity_arguments() {
        assert_eq!(
            launch_unity_args(None, None, "/p"),
            vec!["-projectPath".to_string(), "/p".to_string()],
            "no custom and no config default: the core default is empty"
        );
        assert_eq!(
            launch_unity_args(None, Some(&["-batchmode".to_string()]), "/p"),
            vec![
                "-projectPath".to_string(),
                "/p".to_string(),
                "-batchmode".to_string()
            ]
        );
        assert_eq!(
            launch_unity_args(
                Some(&["-custom".to_string()]),
                Some(&["-batchmode".to_string()]),
                "/p"
            ),
            vec![
                "-projectPath".to_string(),
                "/p".to_string(),
                "-custom".to_string()
            ],
            "the project's custom arguments win over the config default"
        );
    }
}
