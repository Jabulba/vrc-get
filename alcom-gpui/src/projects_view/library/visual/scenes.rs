// SPDX-License-Identifier: MPL-2.0

use super::*;
use Language::*;

const SUNSET: &str = "/home/creator/Projects/SunsetLine";

pub(super) fn cases() -> Vec<Case> {
    vec![
        Case::new("library-list", (1440, 900), |v, _| {
            v.library.prefs.view = LibraryView::List;
            v.library.prefs.collapsed = true;
            v.theme_state.set_compact(true);
        }),
        Case::new("library-gallery", (1440, 900), |v, _| covers(v)),
        Case::new("library-split", (1280, 800), |v, _| {
            covers(v);
            v.library.prefs.view = LibraryView::Split;
            v.library.details.path = SUNSET.into();
            v.library.details.installed = Some(5);
            v.library.details.updates = Some(3);
        })
        .light(),
        Case::new("library-display", (1120, 780), |v, cx| {
            v.library.menu = Some(Panel::Display(cx.focus_handle()));
        }),
        Case::new("library-narrow", (390, 760), |v, _| {
            v.library.prefs.accent = LibraryAccent::Lilac;
        })
        .light()
        .scaled(2.)
        .in_language(Fr),
        Case::new("library-search", (860, 620), |v, _| {
            v.search_query = "unlisted".into();
        })
        .scaled(1.25)
        .in_language(ZhHans),
        Case::new("library-empty", (1080, 720), |v, _| {
            v.state = ProjectListState::Loaded(
                serde_json::from_value(serde_json::json!({
                    "only_in_vcc": [],"only_in_vrc_get":[],"projects":[],
                }))
                .unwrap(),
            );
            v.library.editor_missing = true;
        })
        .light(),
        Case::new("remove-narrow", (420, 754), |v, cx| {
            v.open_remove_dialog(SUNSET.into(), false, cx);
        })
        .in_language(De),
        Case::new("launch-options", (1120, 780), |v, _| {
            v.dialog = Some(ProjectDialog::LaunchOptions(
                dialogs::LaunchOptionsDialogState::new(
                    SUNSET.into(),
                    Some(vec![
                        "-force-d3d11".into(),
                        "-disable-assembly-updater".into(),
                    ]),
                    vec!["-force-d3d11".into()],
                ),
            ));
        }),
        Case::new("missing-unity", (420, 754), |v, _| {
            v.dialog = Some(ProjectDialog::UnityInstall(
                dialogs::UnityInstallDialogState {
                    expected_version: "2022.3.62f1".into(),
                    revision: Some("4c5c3c382c5f".into()),
                    rechecking: false,
                    not_found: false,
                },
            ));
        })
        .light()
        .in_language(Ja),
        Case::new("rosetta", (960, 720), |v, cx| {
            v.open_unity_dependency_dialog(
                UnityDependencyOrigin::Launch {
                    project_path: SUNSET.into(),
                },
                "/opt/unity/a".into(),
                Some("2022.3.62f1".into()),
                MissingUnityDependency::Rosetta,
                cx,
            );
        }),
        Case::new("legacy-migration", (1080, 760), |v, _| {
            v.preview_legacy_copy()
        }),
        Case::new("manage-details", (1440, 900), |v, _| {
            let mut m = manager::tests::catalog(v.env.clone());
            m.project_path = SUNSET.into();
            m.workspace.expanded = Some("com.vrchat.base".into());
            v.manage = Some(m);
        }),
        Case::new("manage-updates", (880, 680), |v, _| {
            let mut m = manager::tests::catalog(v.env.clone());
            m.project_path = SUNSET.into();
            m.workspace.tab = crate::manage::workspace::Tab::Updates;
            v.manage = Some(m);
            v.theme_state.set_compact(true);
        })
        .light()
        .scaled(1.5)
        .in_language(Ru),
        Case::new("manage-review", (1120, 780), package_review),
        Case::new("manage-applying", (1120, 780), package_applying),
        Case::new("manage-applying-narrow", (380, 600), package_applying)
            .scaled(1.25)
            .in_language(De),
        Case::new("migration-narrow", (420, 754), |v, _| {
            let mut m = manager::tests::catalog(v.env.clone());
            let data = m.load.data_mut().unwrap();
            data.details.unity = (2019, 4);
            data.details.unity_str = "2019.4.31f1".into();
            let mut versions = data.unity_versions.clone();
            let target = "2022.3.22f1";
            versions.unity_paths = vec![("/opt/Unity".into(), target.into(), false)];
            m.project_path = "/home/creator/Projects/WindmillIsles".into();
            let mut flow = crate::manage::migration_flow::MigrationFlow::new(
                target.into(),
                "2019.4.31f1".into(),
                true,
                true,
                &versions,
                m.project_path.clone(),
            );
            flow.copy_preview = Some("/home/creator/Projects/WindmillIsles-Migrated".into());
            m.migration = Some(flow);
            v.manage = Some(m);
        })
        .in_language(Es),
        Case::new("repositories", (1280, 800), |v, _| {
            v.packages = repositories::tests::repository_view(v.env.clone()).packages;
        }),
        Case::new("repository-headers", (560, 740), |v, _| {
            let mut s = repositories::tests::repository_view(v.env.clone())
                .packages
                .unwrap();
            s.open_add_dialog();
            let Some(PackagesDialog::AddRepository(AddRepositoryDialog::Entering {
                url,
                headers_open,
                ..
            })) = s.dialog_mut()
            else {
                unreachable!()
            };
            *url = "https://studio.example/vpm.json".into();
            *headers_open = true;
            v.packages = Some(s);
        })
        .light()
        .in_language(ZhHant),
        Case::new("user-packages", (1180, 760), |v, _| {
            let seeded = user_packages::tests::seeded_view(v.env.clone());
            v.state = seeded.state;
            v.packages = seeded.packages;
            v.packages.as_mut().unwrap().local.expanded = Some("/tools/folder-v1".into());
        })
        .in_language(Ko),
        Case::new("templates", (1280, 800), |v, _| v.show_builtin_templates()),
        Case::new("templates-narrow", (440, 760), |v, _| {
            v.show_builtin_templates()
        })
        .light()
        .in_language(De),
        Case::new("new-project", (1180, 800), |v, _| v.preview_world_project()),
        Case::new("logs-details", (1120, 780), |v, cx| {
            v.open_logs(cx);
            let s = v.logs.as_mut().unwrap();
            let entry = logs::tests::entry;
            let error = "Could not refresh Studio Tools.\nThe connection timed out.\nhttps://studio.example/vpm.json";
            s.seed_for_capture(
                vec![
                    entry(LogLevel::Info, "Found 9 projects."),
                    entry(LogLevel::Debug, "Refreshing Studio Tools"),
                    entry(LogLevel::Warn, "Using the cached package list."),
                    entry(LogLevel::Error, error),
                ],
                crate::logs::session::LEVELS.to_vec(),
            );
            s.sync_session(false);
            s.toggle_details(3);
        }),
        Case::new("settings-appearance", (1280, 840), |v, _| settings(v)),
        Case::new("settings-narrow", (390, 780), |v, _| settings(v))
            .light()
            .in_language(Ru),
        Case::new("settings-reset", (1080, 760), |v, _| {
            settings(v);
            v.library.preferences.preview_reset();
        })
        .light(),
        Case::new("setup-hub", (1120, 780), |v, _| {
            setup(v, Some(SetupPage::UnityHub))
        })
        .in_language(Fr),
        Case::new("setup-editor", (400, 760), |v, _| {
            setup(v, Some(SetupPage::Unity))
        })
        .light()
        .in_language(Ja),
        Case::new("setup-review", (1120, 780), |v, _| setup(v, None)),
        Case::new("updates", (1120, 780), |v, _| {
            v.seed_update_dialog_for_capture(updates::tests::offer(
                alcom_core::updater::UpdaterStatus::Updatable,
            ));
        }),
    ]
}

fn covers(view: &mut ProjectsView) {
    let artwork = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/projects_view/library");
    for (project, file) in [
        ("SunsetLine", "preferences/wizard/sunset.png"),
        ("ReiKitsune", "templates/avatars.png"),
        ("AzureCove", "templates/worlds.png"),
    ] {
        view.library.prefs.covers.insert(
            format!("/home/creator/Projects/{project}"),
            artwork.join(file).to_str().unwrap().into(),
        );
    }
}

fn settings_data(view: &ProjectsView) -> (crate::settings::form::SettingsGlobal, SettingsData) {
    let mut global = crate::settings::tests::linux_global();
    global.version = view.app_version.clone();
    let data = SettingsData {
        unity_hub: "/opt/unity-hub".into(),
        unity_paths: ["2022.3.62f1", "2019.4.31f1"]
            .map(|version| {
                (
                    format!("/opt/unity/{version}/Editor/Unity"),
                    version.into(),
                    true,
                )
            })
            .into(),
        default_project_path: "/home/creator/Projects".into(),
        project_backup_path: "/home/creator/Backups".into(),
        ..crate::settings::tests::empty_data()
    };
    (global, data)
}

fn settings(view: &mut ProjectsView) {
    let (global, data) = settings_data(view);
    let mut screen = SettingsScreen::new(view.env.clone(), global);
    screen.seed_for_capture(
        data,
        view.language.code().into(),
        view.theme_state.mode().as_str().into(),
    );
    view.settings = Some(screen);
}

fn setup(view: &mut ProjectsView, page: Option<SetupPage>) {
    let (global, data) = settings_data(view);
    let flags = SetupPage::pages(global.should_install_deep_link)
        .iter()
        .take_while(|&&p| Some(p) != page)
        .fold(0, |flags, p| flags | p.as_flag());
    let mut screen = SetupScreen::new(view.env.clone(), global, SetupPage::Appearance);
    screen.seed_for_capture(
        data,
        view.language.code().into(),
        view.theme_state.mode().as_str().into(),
        page,
        flags,
    );
    view.setup = Some(screen);
}

fn package_review(v: &mut ProjectsView, cx: &mut Context<ProjectsView>) {
    use crate::manage::changes::RequestedOperation;
    use alcom_core::operations::project::{
        TauriPackageChange, TauriPendingProjectChanges, TauriRemoveReason,
    };
    let mut m = manager::tests::catalog(v.env.clone());
    m.project_path = SUNSET.into();
    let id = "com.vrchat.base";
    m.open_confirm(
        TauriPendingProjectChanges {
            changes_version: 1,
            package_changes: vec![(
                id.into(),
                TauriPackageChange::Remove(TauriRemoveReason::Requested),
            )],
            conflicts: vec![],
            skipped_missing: vec![],
            remove_legacy_files: vec![],
            remove_legacy_folders: vec![],
        },
        RequestedOperation::BulkRemoved {
            package_ids: vec![id.into()],
        },
        cx,
    );
    // The user has had time to read the warning and can now confirm.
    m.confirm.as_mut().unwrap().opened -= std::time::Duration::from_secs(2);
    v.manage = Some(m);
}

fn package_applying(v: &mut ProjectsView, _: &mut Context<ProjectsView>) {
    use crate::background::{CancelToken, spawn_task};
    use crate::manage::{
        view::{OpPhase, OpState},
        workspace::{Plans, Results, Scope},
    };
    let mut m = manager::tests::catalog(v.env.clone());
    m.project_path = SUNSET.into();
    let plan = Plans::new(&Scope::new(&m, &Results::new(&m)), m.load.data().unwrap());
    // Keep the real Upgrade all dialog open without writing to a project.
    let (tx, _) = tokio::sync::mpsc::unbounded_channel();
    m.op = Some(OpState {
        operation: plan.operation(false, false).unwrap(),
        phase: OpPhase::Applying(vec![]),
        token: spawn_task::<(), (), _>(
            &v.env.tokio,
            &tx,
            &CancelToken::new(),
            std::future::pending(),
        ),
        progress: None,
    });
    v.manage = Some(m);
}
