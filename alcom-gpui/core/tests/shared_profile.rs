// SPDX-License-Identifier: MPL-2.0

use alcom_core::operations::projects::{
    AddProjectsOutcome, ProjectListListener, TauriUpdatedRealProjectInfo, add_projects_from_paths,
    get_projects, set_favorite_project,
};
use alcom_core::state::SettingsState;
use std::{fs, path::Path, process::Command, sync::Arc};
use vrc_get_vpm::io::DefaultEnvironmentIo;

struct Listener;
impl ProjectListListener for Listener {
    fn update_in_progress(&self, _: bool) {}
    fn project_updated(&self, _: TauriUpdatedRealProjectInfo) {}
}

fn at(root: &Path) -> DefaultEnvironmentIo {
    DefaultEnvironmentIo::new(root.into())
}

#[tokio::test]
async fn two_processes_can_favorite_separate_projects() {
    // Each copy of the test binary has its own Tokio runtime and VPM locks.
    if let Some(profile) = std::env::var_os("GPUI_TEST_FAVORITE_PROFILE") {
        let io = at(Path::new(&profile));
        let project = std::env::var("GPUI_TEST_FAVORITE_PROJECT").unwrap();
        for _ in 0..12 {
            set_favorite_project(&io, &project, true).await.unwrap();
        }
        return;
    }

    let dir = tempfile::tempdir().unwrap();
    let io = at(dir.path());
    let paths = ["Avatar", "World"].map(|name| {
        let path = dir.path().join(name);
        fs::create_dir_all(path.join("Packages")).unwrap();
        fs::create_dir_all(path.join("ProjectSettings")).unwrap();
        fs::write(
            path.join("Packages/vpm-manifest.json"),
            r#"{"dependencies":{},"locked":{}}"#,
        )
        .unwrap();
        fs::write(
            path.join("ProjectSettings/ProjectVersion.txt"),
            "m_EditorVersion: 2022.3.6f1\nm_EditorVersionWithRevision: 2022.3.6f1 (b9e6e7e9fa2d)\n",
        )
        .unwrap();
        path.to_str().unwrap().to_owned()
    });
    let added = add_projects_from_paths(&SettingsState::new(), &io, paths.to_vec())
        .await
        .unwrap();
    assert_eq!(added, AddProjectsOutcome::Successful);

    let children = paths.map(|path| {
        Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "two_processes_can_favorite_separate_projects"])
            .env("GPUI_TEST_FAVORITE_PROFILE", dir.path())
            .env("GPUI_TEST_FAVORITE_PROJECT", path)
            .spawn()
            .unwrap()
    });
    for mut child in children {
        assert!(child.wait().unwrap().success());
    }

    // Check the normal view and also the view restored from the shared VCC
    // database alone. A stale LiteDB write can be hidden by the SQLite copy.
    let copy = tempfile::tempdir().unwrap();
    fs::copy(
        dir.path().join("vcc.liteDb"),
        copy.path().join("vcc.liteDb"),
    )
    .unwrap();
    for root in [dir.path(), copy.path()] {
        let list = get_projects(&SettingsState::new(), &at(root), Arc::new(Listener))
            .await
            .unwrap();
        assert_eq!(list.projects().len(), 2);
        for p in list.projects() {
            assert!(p.favorite(), "{} lost its star", p.name());
        }
    }
}
