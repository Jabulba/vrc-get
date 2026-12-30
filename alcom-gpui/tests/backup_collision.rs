// SPDX-License-Identifier: MPL-2.0

use alcom_core::state::{GuiConfigState, SettingsState};
use alcom_gpui::manage::backup::create_backup;
use std::fs;
use vrc_get_vpm::io::DefaultEnvironmentIo;

#[tokio::test]
async fn backup_collision_keeps_previous_archive() {
    let tmp = tempfile::tempdir().unwrap();
    let project = tmp.path().join("MyProject");
    for dir in ["Assets", "Packages", "ProjectSettings"] {
        fs::create_dir_all(project.join(dir)).unwrap();
    }
    fs::write(project.join("Assets/scene.txt"), b"backup collision test").unwrap();
    fs::write(project.join("Packages/manifest.json"), b"{}").unwrap();
    fs::write(
        project.join("ProjectSettings/ProjectVersion.txt"),
        b"m_EditorVersion: 2022.3.62f1\n",
    )
    .unwrap();
    let backups = tmp.path().join("Backups");
    let io = DefaultEnvironmentIo::new(tmp.path().to_path_buf().into_boxed_path());
    let settings = SettingsState::new();
    {
        let mut edit = settings.load_mut(&io).await.unwrap();
        edit.set_project_backup_path(backups.to_str().unwrap());
        edit.require_save();
        edit.save().await.unwrap();
    }
    let config = GuiConfigState::new_load(&io).await.unwrap();
    let mut path = create_backup(&settings, &config, &io, project.to_str().unwrap(), |_| {})
        .await
        .unwrap();
    for _ in 0..4 {
        let previous = fs::read(&path).unwrap();
        assert!(previous.starts_with(b"PK"));
        match create_backup(&settings, &config, &io, project.to_str().unwrap(), |_| {}).await {
            Ok(next) => path = next,
            Err(e) => {
                eprintln!(
                    "Second backup refused: {e:?}, original length {}",
                    previous.len()
                );
                let after = fs::read(&path).expect("a failed second backup removed the first ZIP");
                assert_eq!(previous, after);
                return;
            }
        }
    }
    panic!("timeout without a collision");
}
