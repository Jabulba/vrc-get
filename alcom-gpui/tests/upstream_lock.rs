// SPDX-License-Identifier: MPL-2.0

#![cfg(unix)]

use std::{fs, time::Duration};
use vrc_get_vpm::{environment::VccDatabaseConnection, io::DefaultEnvironmentIo};

#[tokio::test]
async fn alias_and_original_serialize_access_to_the_same_database() {
    let tmp = tempfile::tempdir().unwrap();
    let real = tmp.path().join("real");
    let alias = tmp.path().join("alias");
    fs::create_dir_all(&real).unwrap();
    std::os::unix::fs::symlink(&real, &alias).unwrap();
    let a = DefaultEnvironmentIo::new(real.into_boxed_path());
    let b = DefaultEnvironmentIo::new(alias.into_boxed_path());
    let first = VccDatabaseConnection::connect(&a).await.unwrap();
    first.save(&a).await.unwrap();
    let exact = tokio::time::timeout(
        Duration::from_millis(150),
        VccDatabaseConnection::connect(&a),
    )
    .await;
    assert!(exact.is_err(), "control: same path should block");
    let aliased = tokio::time::timeout(
        Duration::from_millis(300),
        VccDatabaseConnection::connect(&b),
    )
    .await;
    if let Ok(result) = aliased {
        result.unwrap();
        panic!(
            "a second writer opened the same database using a symlink while first was still locked"
        );
    }
    drop(first);
}
