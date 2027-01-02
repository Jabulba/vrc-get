// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::packages::templates::WORLDS_TEMPLATE_ID;
use crate::projects_view::tests::{drive_until, seeded_projects, test_env};
use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext, point, size};
use std::fs;

const LIGHTING: &str = "studio.world.lighting";
const TOOLKIT: &str = "dev.world.toolkit";

fn definition(id: &str, name: &str) -> serde_json::Value {
    serde_json::json!({
        "$type":"com.anatawa12.vrc-get.custom-template","formatVersion":"1.0",
        "id":id,"displayName":name,"base":WORLDS_TEMPLATE_ID,
        "unityVersion":"2022.3.22","vpmDependencies":{(TOOLKIT):"2.x"},"unityPackages":[]
    })
}

async fn seed(env: &crate::app::AppEnv, root: &Path) -> PathBuf {
    {
        let mut settings = env.settings.load_mut(&env.io).await.unwrap();
        settings.set_ignore_official_repository(true);
        settings.set_ignore_curated_repository(true);
        settings.set_default_project_path(root.to_str().unwrap());
        settings.require_save();
        settings.save().await.unwrap();
    }
    let mut paths = vec![];
    for (id, version) in [
        ("com.vrchat.base", "3.9.0"),
        ("com.vrchat.worlds", "3.9.0"),
        (TOOLKIT, "2.0.0"),
        (TOOLKIT, "1.7.2"),
    ] {
        let path = root.join(format!("{id}-{version}"));
        fs::create_dir(&path).unwrap();
        let mut package = serde_json::json!({"name":id,"version":version,"url":""});
        if id == "com.vrchat.worlds" {
            package["vpmDependencies"] = serde_json::json!({"com.vrchat.base":"3.x"});
        }
        fs::write(path.join("package.json"), package.to_string()).unwrap();
        paths.push(path.to_string_lossy().into_owned());
    }
    alcom_core::operations::packages::add_user_packages(
        &env.settings,
        &env.packages,
        &env.io,
        paths,
    )
    .await
    .unwrap();
    alcom_core::templates::save_template_file(
        &env.io,
        "World with lighting",
        definition(LIGHTING, "World with lighting")
            .to_string()
            .as_bytes(),
    )
    .await
    .unwrap()
}

fn open_templates<'a>(
    cx: &'a mut TestAppContext,
    env: &crate::app::AppEnv,
) -> (Entity<ProjectsView>, &'a mut VisualTestContext) {
    let (view, cx) = cx.add_window_view(|_, cx| {
        let mut v = ProjectsView::new(env.clone());
        v.language = Language::En;
        v.setup = None;
        v.state = ProjectListState::Loaded(seeded_projects());
        v.open_resource(PackagesTab::Templates, cx);
        v
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    wait_for_templates(&view, cx);
    (view, cx)
}

fn wait_for_templates(view: &Entity<ProjectsView>, cx: &mut TestAppContext) {
    drive_until(cx, "template catalog", |cx| {
        view.read_with(cx, |v, _| {
            let ws = &v.library.templates;
            ws.catalog.is_some()
                && ws.work.is_none()
                && !v.packages.as_ref().unwrap().template_busy()
        })
    });
}

fn click(cx: &mut VisualTestContext, id: &'static str) {
    let pos = cx
        .debug_bounds(id)
        .unwrap_or_else(|| panic!("missing {id}"))
        .center();
    cx.simulate_click(pos, Modifiers::default());
    cx.run_until_parked();
}

#[cfg(debug_assertions)]
#[gpui::test]
async fn vcc_templates_only_offer_open_folder(cx: &mut TestAppContext) {
    use crate::projects_view::{library::tests::navigation, tests::create_test_project};

    cx.executor().allow_parking();
    let (env, dir, runtime) = test_env();
    runtime.block_on(seed(&env, dir.path()));
    let shared = create_test_project(&dir.path().join("Templates"), "Shared");
    fs::write(shared.join("package.json"), "{}").unwrap();
    let (view, cx) = open_templates(cx, &env);
    cx.simulate_accessibility_activation();
    view.update(cx, |v, cx| v.set_packages_search("Shared", cx));
    cx.run_until_parked();
    assert!(
        cx.debug_bounds("template-star-com.anatawa12.vrc-get.vcc.Shared")
            .is_none()
    );
    click(cx, "template-actions-com.anatawa12.vrc-get.vcc.Shared");
    let tree = navigation::tree(cx);
    let items = tree["nodes"]
        .as_object()
        .unwrap()
        .values()
        .filter(|n| n["aria"]["role"] == "MenuItem")
        .map(|n| n["aria"]["label"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(items, ["Open folder"]);
}

#[gpui::test]
async fn template_star_saves_both_favorite_choices(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (env, dir, runtime) = test_env();
    runtime.block_on(seed(&env, dir.path()));
    let (view, cx) = open_templates(cx, &env);
    view.update(cx, |v, cx| v.set_packages_search(LIGHTING, cx));
    cx.run_until_parked();
    for favorite in [true, false] {
        click(cx, "template-star-studio.world.lighting");
        wait_for_templates(&view, cx);
        let saved = runtime
            .block_on(alcom_core::state::GuiConfigState::new_load(&env.io))
            .unwrap();
        assert_eq!(
            saved
                .get()
                .favorite_templates
                .iter()
                .any(|id| id == LIGHTING),
            favorite
        );
    }
}

fn ask_to_remove_lighting(view: &Entity<ProjectsView>, cx: &mut VisualTestContext) {
    view.update(cx, |v, cx| v.set_packages_search(LIGHTING, cx));
    cx.run_until_parked();
    click(cx, "template-summary-studio.world.lighting");
    assert!(
        view.read_with(cx, |v, _| v.library.templates.expanded.as_deref()
            == Some(LIGHTING))
    );
    click(cx, "template-actions-studio.world.lighting");
    cx.simulate_keystrokes("up enter");
}

fn confirm_removal(view: &Entity<ProjectsView>, cx: &mut VisualTestContext) {
    click(cx, "remove-template");
    wait_for_templates(view, cx);
    view.read_with(cx, |v, _| {
        let ws = &v.library.templates;
        assert!(ws.expanded.is_none());
        assert!(!v.template_modal_open());
        assert!(!ws.catalog.as_ref().unwrap().entries.contains_key(LIGHTING));
    });
}

#[gpui::test]
async fn removal_refreshes_the_list_if_the_template_is_already_gone(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (env, dir, runtime) = test_env();
    let original = dir.path().join(runtime.block_on(seed(&env, dir.path())));
    let (view, cx) = open_templates(cx, &env);
    ask_to_remove_lighting(&view, cx);

    // Another caller refreshes the shared template list while the dialog is open.
    fs::remove_file(original).unwrap();
    let store = view.read_with(cx, |v, _| {
        v.packages.as_ref().unwrap().templates_state().clone()
    });
    runtime
        .block_on(
            alcom_core::operations::projects::get_project_creation_information(
                &env.settings,
                &store,
                &env.config,
                &env.io,
            ),
        )
        .unwrap();
    confirm_removal(&view, cx);
    assert!(!view.read_with(cx, |v, _| {
        v.toasts.iter().any(|t| t.kind == ToastKind::Success)
    }));
}

#[cfg(target_os = "linux")]
#[gpui::test]
async fn confirming_removal_moves_the_selected_template_to_trash(cx: &mut TestAppContext) {
    // The FreeDesktop Trash and the test profile must share a filesystem.
    // Give this test its own data directory without changing other tests' environment.
    if std::env::var_os("GPUI_TEST_PRIVATE_TRASH").is_none() {
        let home = tempfile::tempdir().unwrap();
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .arg("templates::tests::confirming_removal_moves_the_selected_template_to_trash")
            .env("GPUI_TEST_PRIVATE_TRASH", "1")
            .env("HOME", home.path())
            .env("XDG_DATA_HOME", home.path())
            .env("TMPDIR", home.path())
            .status()
            .unwrap();
        assert!(child.success());
        assert_eq!(
            fs::read_dir(home.path().join("Trash/files"))
                .unwrap()
                .count(),
            1
        );
        return;
    }
    cx.executor().allow_parking();
    let (env, dir, runtime) = test_env();
    let home = PathBuf::from(std::env::var_os("XDG_DATA_HOME").unwrap());
    assert_eq!(dir.path().parent(), Some(home.as_path()));
    let original = dir.path().join(runtime.block_on(seed(&env, dir.path())));
    let before = fs::read(&original).unwrap();
    let (view, cx) = open_templates(cx, &env);
    ask_to_remove_lighting(&view, cx);
    assert!(original.exists());
    confirm_removal(&view, cx);
    assert!(view.read_with(cx, |v, _| {
        v.toasts.iter().any(|t| t.kind == ToastKind::Success)
    }));
    assert!(!original.exists());
    let trashed = home.join("Trash/files").join(original.file_name().unwrap());
    assert_eq!(fs::read(trashed).unwrap(), before);
}

/// Resolve two versions from user packages, then compare the actual installed
/// manifest with the preview. No external repositories or real Unity home.
#[gpui::test]
async fn duplicate_edit_preview_and_create(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (env, dir, runtime) = test_env();
    let original = dir.path().join(runtime.block_on(seed(&env, dir.path())));
    let before = fs::read(&original).unwrap();
    let (view, cx) = open_templates(cx, &env);
    #[cfg(debug_assertions)]
    crate::projects_view::library::tests::navigation::check_controls(cx);
    view.update(cx, |v, cx| {
        let catalog = v.library.templates.catalog.as_ref().unwrap();
        assert!(catalog.entries[LIGHTING].matches("toolkit", Language::En));
        assert!(
            !catalog
                .bases(Some(LIGHTING))
                .iter()
                .any(|t| t.info.id == LIGHTING)
        );
        assert_eq!(catalog.packages[TOOLKIT].versions.len(), 2);
        v.edit_template(Some(LIGHTING), true, cx);
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("secondary-a");
    cx.simulate_input("Evening");
    view.update(cx, |v, cx| {
        let ws = &mut v.library.templates;
        let d = ws.draft_mut().unwrap();
        assert_eq!(d.name, "Evening");
        assert!(d.id.is_none());
        d.packages.insert(TOOLKIT.into(), "~1.7.0".into());
        assert_eq!(
            ws.draft().unwrap().error(ws.catalog.as_ref().unwrap()),
            None
        );
        v.save_draft(cx);
    });
    wait_for_templates(&view, cx);
    assert_eq!(fs::read(&original).unwrap(), before);
    view.update(cx, |v, cx| {
        let ws = &v.library.templates;
        let id = ws.expanded.as_ref().unwrap().clone();
        assert_ne!(id, LIGHTING);
        assert_eq!(
            ws.catalog.as_ref().unwrap().entries[&id].info.display_name,
            "Evening"
        );
        let s = v.packages.as_ref().unwrap();
        v.start_template_project(
            s.creation_load_state().data().unwrap().clone(),
            s.templates_state().clone(),
            Some(id),
            cx,
        );
    });
    drive_until(cx, "template resolution", |cx| {
        view.read_with(cx, |v, _| v.library.templates.preview.result.is_some())
    });
    let target = dir.path().join("Sunset");
    assert!(!target.exists());
    cx.simulate_input("Sunset");
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(550));
    drive_until(cx, "name check", |cx| {
        view.read_with(cx,|v,_|matches!(&v.dialog,Some(ProjectDialog::Create(s)) if crate::projects::dialogs::valid_project_name(&s.check)))
    });
    view.update(cx, |v, cx| {
        let preview = v
            .library
            .templates
            .preview
            .result
            .as_ref()
            .unwrap()
            .as_ref()
            .unwrap();
        assert_eq!(
            preview
                .packages
                .iter()
                .find(|p| p.id == TOOLKIT)
                .unwrap()
                .version,
            "1.7.2"
        );
        assert!(preview.packages.iter().any(|p| p.id == "com.vrchat.base"));
        let Some(ProjectDialog::Create(s)) = &v.dialog else {
            panic!()
        };
        assert_eq!(s.name_raw, "Sunset");
        assert_eq!(s.location, dir.path());
        // Race the name check without changing the validated form.
        fs::create_dir(&target).unwrap();
        fs::write(target.join("untouched"), "existing data").unwrap();
        v.submit_new_project(cx);
    });
    drive_until(cx, "conflicting destination", |cx| {
        view.read_with(cx, |v, _| !matches!(&v.dialog, Some(ProjectDialog::Create(s)) if matches!(s.phase, CreatePhase::Creating(_))))
    });
    assert_eq!(
        fs::read(target.join("untouched")).unwrap(),
        b"existing data"
    );
    view.update(cx, |v, cx| {
        let Some(ProjectDialog::Create(s)) = &v.dialog else {
            panic!("New project lost the draft")
        };
        assert_eq!(s.name_raw, "Sunset");
        assert_eq!(s.location, dir.path());
        assert_eq!(
            s.template_id,
            *v.library.templates.expanded.as_ref().unwrap()
        );
        assert!(!crate::projects::dialogs::valid_project_name(&s.check));
        v.set_create_name("Sunset Retry", cx);
    });
    cx.run_until_parked();
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(550));
    cx.run_until_parked();
    let target = dir.path().join("Sunset Retry");
    view.update(cx, |v, cx| v.submit_new_project(cx));
    drive_until(cx, "create project", |cx| {
        view.read_with(cx, |v, _| v.dialog.is_none())
    });
    view.read_with(cx, |v, _| assert!(v.manage.is_some()));
    let manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(target.join("Packages/vpm-manifest.json")).unwrap())
            .unwrap();
    assert_eq!(manifest["locked"][TOOLKIT]["version"], "1.7.2");
    assert_eq!(manifest["locked"]["com.vrchat.base"]["version"], "3.9.0");
}

/// The first launch may open a mixed batch before Templates has a catalog.
#[gpui::test]
async fn opening_templates_then_a_link_waits_for_review_and_respects_cancel(
    cx: &mut TestAppContext,
) {
    cx.executor().allow_parking();
    let (env, dir, runtime) = test_env();
    runtime.block_on(seed(&env, dir.path()));
    let new = dir.path().join("Day.alcomtemplate");
    fs::write(&new, definition("studio.day", "Day").to_string()).unwrap();
    let missing = dir.path().join("Missing.alcomtemplate");
    let (view, cx) = cx.add_window_view(|_, cx| {
        let mut v = ProjectsView::new(env.clone());
        v.setup = None;
        v.state = ProjectListState::Loaded(seeded_projects());
        v.deliver_cli_args(
            cx,
            vec![
                new.to_string_lossy().into_owned(),
                missing.to_string_lossy().into_owned(),
                "vcc://vpm/addRepo?url=https://example.test/source.json".into(),
            ],
        );
        v
    });
    cx.simulate_resize(size(px(1120.), px(780.)));
    drive_until(cx, "template file review", |cx| {
        view.read_with(cx, |v, _| {
            let Some(Modal::Import(items)) = &v.library.templates.modal else {
                return false;
            };
            assert_eq!(items.len(), 2);
            assert!(items[0].selected);
            assert!(items[1].data.is_none());
            assert_eq!(v.incoming.len(), 1);
            true
        })
    });
    cx.simulate_keystrokes("escape");
    drive_until(cx, "next repository link", |cx| {
        view.read_with(cx, |v, _| {
            v.native_repositories_open()
                && matches!(
                    v.packages.as_ref().unwrap().dialog(),
                    Some(PackagesDialog::AddRepository(AddRepositoryDialog::Entering { url, .. }))
                        if url == "https://example.test/source.json"
                )
        })
    });
    let installed = runtime.block_on(alcom_core::templates::load_alcom_templates(&env.io));
    assert_eq!(installed.len(), 1);
    assert_eq!(installed[0].1.id.as_deref(), Some(LIGHTING));
}

#[gpui::test]
async fn retrying_an_import_skips_files_that_already_saved(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (env, dir, runtime) = test_env();
    let root = dir.path();
    let original = root.join(runtime.block_on(seed(&env, root)));
    let permissions = fs::metadata(&original).unwrap().permissions();
    let mut protected = permissions.clone();
    protected.set_readonly(true);
    fs::set_permissions(&original, protected).unwrap();
    if fs::OpenOptions::new().write(true).open(&original).is_ok() {
        // A privileged test runner can still write to a read-only file.
        fs::set_permissions(&original, permissions).unwrap();
        return;
    }
    let paths = [("studio.day", "Day"), (LIGHTING, "Evening")].map(|(id, name)| {
        let path = root.join(format!("{name}.alcomtemplate"));
        fs::write(&path, definition(id, name).to_string()).unwrap();
        path.to_string_lossy().into_owned()
    });
    let (view, cx) = cx.add_window_view(|_, cx| {
        let mut v = ProjectsView::new(env.clone());
        v.setup = None;
        v.state = ProjectListState::Loaded(seeded_projects());
        v.deliver_cli_args(cx, paths.into());
        v
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    drive_until(cx, "review", |cx| {
        view.read_with(cx, |v, _| {
            matches!(v.library.templates.modal, Some(Modal::Import(_)))
        })
    });
    click(cx, "incoming-template-1");
    click(cx, "apply-template-import");
    drive_until(cx, "read-only error", |cx| {
        view.read_with(cx, |v, _| {
            v.toasts.iter().any(|t| t.kind == ToastKind::Error)
        })
    });
    fs::set_permissions(&original, permissions).unwrap();
    view.read_with(cx, |v, _| {
        let Some(Modal::Import(items)) = &v.library.templates.modal else {
            panic!()
        };
        assert_eq!(items.len(), 1);
        assert!(items[0].selected && items[0].name == "Evening");
        assert!(v.toasts.iter().any(|t| t.title == "Imported 1 template"));
    });
    click(cx, "apply-template-import");
    drive_until(cx, "retry", |cx| {
        view.read_with(cx, |v, _| {
            v.library.templates.modal.is_none() && v.library.templates.work.is_none()
        })
    });
    let installed = runtime.block_on(alcom_core::templates::load_alcom_templates(&env.io));
    assert_eq!(installed.len(), 2);
    assert_eq!(
        fs::read_to_string(original).unwrap(),
        definition(LIGHTING, "Evening").to_string()
    );
}

/// Simulate choosing files, including a replacement, an unreadable template
/// and a duplicate. Only the selection reviewed by the user may reach disk.
#[gpui::test]
async fn import_review_and_export(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (env, dir, runtime) = test_env();
    let root = dir.path();
    let original = root.join(runtime.block_on(seed(&env, root)));
    let before = fs::read(&original).unwrap();
    let write = |name: &str, data: &[u8]| {
        let path = root.join(format!("{name}.alcomtemplate"));
        fs::write(&path, data).unwrap();
        path
    };
    let replacement = definition(LIGHTING, "Golden hour").to_string();
    let existing = write("replacement", replacement.as_bytes());
    let valid = write(
        "valid",
        definition("studio.day", "Day").to_string().as_bytes(),
    );
    let broken = write("invalid", b"not JSON");
    let mut missing = definition("studio.forest", "Forest");
    missing["unityPackages"] = serde_json::json!([root.join("Pines.unitypackage")]);
    let files = write("missing", missing.to_string().as_bytes());
    let (view, cx) = open_templates(cx, &env);
    cx.simulate_click(point(px(1187.), px(54.)), Modifiers::default());
    cx.run_until_parked();
    assert!(cx.did_prompt_for_paths());
    cx.simulate_path_prompt_response(|options| {
        assert!(options.files && options.multiple && !options.directories);
        Some(vec![
            valid.clone(),
            existing.clone(),
            broken,
            valid,
            files.clone(),
        ])
    });
    wait_for_templates(&view, cx);
    assert_eq!(fs::read(&original).unwrap(), before);
    fs::write(&existing, b"contents changed after review").unwrap();
    view.update(cx, |v, cx| {
        let Some(Modal::Import(choices)) = &mut v.library.templates.modal else {
            panic!()
        };
        assert_eq!(
            choices.iter().map(|i| i.selected).collect::<Vec<_>>(),
            [true, false, false, false, false]
        );
        assert_eq!(choices[1].previous.as_deref(), Some("World with lighting"));
        assert!(choices[2].data.is_none() && choices[3].data.is_none());
        assert!(
            choices[4]
                .issue
                .as_ref()
                .unwrap()
                .contains("Pines.unitypackage")
        );
        choices[1].selected = true;
        choices[4].selected = true;
        cx.notify();
    });
    cx.run_until_parked();
    let apply = cx
        .debug_bounds("apply-template-import")
        .map(|b| b.center())
        .unwrap_or(point(px(900.), px(795.)));
    // A second import claims the last ID while the review is open. Neither
    // the new file nor the earlier replacement should have reached disk.
    let forest = runtime
        .block_on(alcom_core::templates::save_template_file(
            &env.io,
            "Other forest",
            definition("studio.forest", "Other forest")
                .to_string()
                .as_bytes(),
        ))
        .unwrap();
    cx.simulate_click(apply, Modifiers::default());
    wait_for_templates(&view, cx);
    assert_eq!(fs::read(&original).unwrap(), before);
    let installed = runtime.block_on(alcom_core::templates::load_alcom_templates(&env.io));
    assert_eq!(installed.len(), 2);
    assert!(root.join(forest).exists());
    view.update(cx, |v, cx| {
        let Some(Modal::Import(choices)) = &mut v.library.templates.modal else {
            panic!("the conflict should return to the review")
        };
        assert!(choices[0].selected && choices[1].selected);
        assert_eq!(choices[4].previous.as_deref(), Some("Other forest"));
        assert!(!choices[4].selected);
        choices[4].selected = true;
        cx.notify();
    });
    cx.run_until_parked();
    cx.simulate_click(apply, Modifiers::default());
    wait_for_templates(&view, cx);
    assert_eq!(fs::read_to_string(&original).unwrap(), replacement);
    view.update(cx, |v, cx| {
        let catalog = v.library.templates.catalog.as_ref().unwrap();
        assert!(catalog.entries["studio.day"].usable());
        assert!(!catalog.entries["studio.forest"].usable());
        v.set_packages_search("studio.forest", cx);
    });
    // Moving up from Remove skips Export for templates with local files.
    cx.run_until_parked();
    click(cx, "template-actions-studio.forest");
    cx.simulate_keystrokes("up up enter");
    view.read_with(cx, |v, _| {
        let copy = v.library.templates.draft().expect("Duplicate is next");
        assert!(copy.id.is_none());
    });
    cx.simulate_keystrokes("escape");
    view.update(cx, |v, cx| v.set_packages_search(LIGHTING, cx));
    cx.run_until_parked();
    click(cx, "template-actions-studio.world.lighting");
    cx.simulate_keystrokes("up up enter");
    wait_for_templates(&view, cx);
    view.read_with(cx, |v, _| {
        let Some(Modal::Export(export)) = &v.library.templates.modal else {
            panic!()
        };
        assert_eq!(export.bytes.as_ref(), replacement.as_bytes());
        assert!(export.json.contains("Golden hour"));
    });
    assert!(
        runtime
            .block_on(data::prepare_export(files, Language::En))
            .is_err()
    );
    let dest = root.join("export.alcomtemplate");
    click(cx, "save-template-file");
    cx.simulate_new_path_selection(|_| Some(dest.clone()));
    wait_for_templates(&view, cx);
    assert_eq!(fs::read(dest).unwrap(), replacement.as_bytes());
    assert!(!view.read_with(cx, |v, _| v.template_modal_open()));

    // The template menu must still ask before removing a file.
    click(cx, "template-actions-studio.world.lighting");
    cx.simulate_keystrokes("up enter");
    view.read_with(cx, |v, _| {
        assert!(matches!(&v.library.templates.modal, Some(Modal::Remove(id)) if id == LIGHTING));
    });
    cx.simulate_keystrokes("escape");
    assert!(!view.read_with(cx, |v, _| v.template_modal_open()));
    assert_eq!(fs::read(original).unwrap(), replacement.as_bytes());
}
#[gpui::test]
async fn choose_base_package_and_local_files(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (env, dir, runtime) = test_env();
    runtime.block_on(seed(&env, dir.path()));
    let (view, cx) = open_templates(cx, &env);
    cx.simulate_click(point(px(1320.), px(54.)), Modifiers::default());
    cx.run_until_parked();
    cx.simulate_input("Studio");
    macro_rules! click {
        ($id:literal,$x:literal,$y:literal) => {
            cx.run_until_parked();
            let pos = cx
                .debug_bounds($id)
                .map(|b| b.center())
                .unwrap_or(point(px($x), px($y)));
            cx.simulate_click(pos, Modifiers::default());
            cx.run_until_parked();
        };
    }
    click!("template-base", 584., 359.);
    assert!(view.read_with(cx, |v, _| v.library.templates.menu.is_some()));
    cx.simulate_keystrokes("down down enter");
    view.read_with(cx, |v, _| {
        assert!(v.library.templates.menu.is_none());
        let d = v.library.templates.draft().unwrap();
        assert_eq!(d.name, "Studio");
        assert_eq!(d.base, WORLDS_TEMPLATE_ID);
    });
    assert!(env.packages.get().is_none());
    click!("add-requirement", 936., 459.);
    drive_until(cx, "package sources on first use", |cx| {
        view.read_with(cx, |v, _| v.library.templates.catalog_task.is_none())
    });
    assert!(env.packages.get().is_some());
    cx.simulate_input("toolkit");
    cx.simulate_keystrokes("enter");
    view.read_with(cx, |v, _| {
        assert_eq!(v.library.templates.draft().unwrap().packages[TOOLKIT], "*")
    });
    click!("choose-unity-files", 936., 536.);
    let file = dir.path().join("Lighting.unitypackage");
    fs::write(&file, b"fixture").unwrap();
    cx.simulate_path_prompt_response(|options| {
        assert!(options.files && options.multiple && !options.directories);
        Some(vec![
            file.clone(),
            file.clone(),
            dir.path().join("notes.txt"),
        ])
    });
    cx.run_until_parked();
    view.read_with(cx, |v, _| {
        assert_eq!(v.library.templates.draft().unwrap().files, [file])
    });
    cx.simulate_keystrokes("escape");
    assert!(!view.read_with(cx, |v, _| v.template_modal_open()));
    assert_eq!(
        runtime
            .block_on(alcom_core::templates::load_alcom_templates(&env.io))
            .len(),
        1
    );
}
#[test]
fn templates_with_missing_or_cyclic_bases_are_repairable() {
    let (env, dir, runtime) = test_env();
    runtime.block_on(async {
        seed(&env, dir.path()).await;
        for (id, base) in [
            ("cycle.a", "cycle.b"),
            ("cycle.b", "cycle.a"),
            ("orphan", "absent"),
            ("child", LIGHTING),
        ] {
            let mut value = definition(id, id);
            value["base"] = base.into();
            alcom_core::templates::save_template_file(&env.io, id, value.to_string().as_bytes())
                .await
                .unwrap();
        }
        let store = Arc::new(TemplatesState::default());
        let info = alcom_core::operations::projects::get_project_creation_information(
            &env.settings,
            &store,
            &env.config,
            &env.io,
        )
        .await
        .unwrap();
        let catalog = Catalog::load(env.clone(), store, info.templates_version(), Language::En)
            .await
            .unwrap();
        for id in ["cycle.a", "cycle.b", "orphan"] {
            let entry = &catalog.entries[id];
            assert!(!entry.usable());
            let mut draft = Draft::new(Some(entry), false, Language::En);
            assert!(draft.error(&catalog).is_some());
            draft.base = WORLDS_TEMPLATE_ID.into();
            assert!(draft.error(&catalog).is_none());
        }
        assert!(catalog.entries["child"].usable());
        assert!(
            !catalog
                .bases(Some(LIGHTING))
                .iter()
                .any(|e| e.info.id == "child")
        );
    });
}

/// The Projects toolbar has its own template snapshot. Switching versions or
/// canceling the modal must not create a project or leave a stale preview.
#[gpui::test]
async fn project_library_uses_the_same_template_picker(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (env, dir, runtime) = test_env();
    runtime.block_on(seed(&env, dir.path()));
    runtime
        .block_on(alcom_core::operations::templates::set_template_favorite(
            &env.config,
            LIGHTING,
            true,
        ))
        .unwrap();
    let (view, cx) = cx.add_window_view(|_, cx| {
        let mut v = ProjectsView::new(env.clone());
        v.setup = None;
        v.state = ProjectListState::Loaded(seeded_projects());
        v.start_create_project(cx);
        v
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    drive_until(cx, "preview from Projects", |cx| {
        view.read_with(cx, |v, _| v.library.templates.preview.result.is_some())
    });
    cx.simulate_input("Night");
    view.update(cx, |v, cx| {
        let Some(ProjectDialog::Create(s)) = &v.dialog else {
            panic!()
        };
        assert_eq!(s.template_id, LIGHTING);
        assert_eq!(s.name_raw, "Night");
        v.change_project_template(WORLDS_TEMPLATE_ID.into(), cx);
        assert!(v.library.templates.preview.result.is_none());
    });
    drive_until(cx, "new preview", |cx| {
        view.read_with(cx, |v, _| v.library.templates.preview.result.is_some())
    });
    view.read_with(cx, |v, _| {
        let plan = v
            .library
            .templates
            .preview
            .result
            .as_ref()
            .unwrap()
            .as_ref()
            .unwrap();
        assert!(!plan.packages.iter().any(|p| p.id == TOOLKIT));
    });
    cx.simulate_keystrokes("escape");
    assert!(view.read_with(cx, |v, _| v.dialog.is_none()
        && v.library.templates.preview.result.is_none()));
    assert!(!dir.path().join("Night").exists());
}
#[test]
fn preview_resolves_vcc_dependencies_without_writing_the_original_folder() {
    let (env, dir, runtime) = test_env();
    runtime.block_on(async {
        seed(&env, dir.path()).await;
        let folder =
            crate::projects_view::tests::create_test_project(dir.path(), "Templates/Studio");
        fs::write(folder.join("package.json"), "{}").unwrap();
        let manifest = folder.join("Packages/vpm-manifest.json");
        let before =
            serde_json::json!({"dependencies":{(TOOLKIT):{"version":"2.0.0"}},"locked":{}})
                .to_string();
        fs::write(&manifest, &before).unwrap();
        let store = Arc::new(TemplatesState::default());
        let info = alcom_core::operations::projects::get_project_creation_information(
            &env.settings,
            &store,
            &env.config,
            &env.io,
        )
        .await
        .unwrap();
        let version = info.templates_version();
        let catalog = Catalog::load(env.clone(), store.clone(), version, Language::En)
            .await
            .unwrap();
        let entry = catalog
            .entries
            .values()
            .find(|t| t.category() == Category::Vcc)
            .unwrap();
        assert_eq!(entry.contents.packages[0].id, TOOLKIT);
        assert!(entry.usable());
        assert!(
            !catalog
                .bases(None)
                .iter()
                .any(|t| t.category() == Category::Vcc)
        );
        let plan = catalog::preview(
            env.clone(),
            store,
            version,
            entry.info.id.clone(),
            entry.info.unity_versions[0].clone(),
        )
        .await
        .unwrap();
        assert_eq!(plan.packages[0].version, "2.0.0");
        assert_eq!(fs::read_to_string(&manifest).unwrap(), before);
        assert!(!folder.join("Packages").join(TOOLKIT).exists());
    });
}

#[cfg(target_os = "linux")]
impl ProjectsView {
    pub(in crate::projects_view::library) fn show_builtin_templates(&mut self) {
        let env = &self.env;
        let mut screen = PackagesScreen::new(env.clone());
        let store = screen.templates_state().clone();
        let info = env
            .tokio
            .block_on(get_project_creation_information(
                &env.settings,
                &store,
                &env.config,
                &env.io,
            ))
            .unwrap();
        let version = info.templates_version();
        let catalog = env
            .tokio
            .block_on(Catalog::load(env.clone(), store, version, self.language))
            .unwrap();
        screen.seed_templates(info);
        self.library.templates.loaded = Some((version, self.language));
        self.library.templates.catalog = Some(Arc::new(catalog));
        self.packages = Some(screen);
    }

    pub(in crate::projects_view::library) fn preview_world_project(&mut self) {
        self.show_builtin_templates();
        let screen = self.packages.as_ref().unwrap();
        let mut state = create::initial_state(
            screen.creation_load_state().data().unwrap().clone(),
            screen.templates_state().clone(),
        );
        let ws = &mut self.library.templates;
        let world = &ws.catalog.as_ref().unwrap().entries[WORLDS_TEMPLATE_ID];
        state.template_id = world.info.id.clone();
        state.unity_version = world.info.unity_versions[0].clone();
        state.name_raw = "Evening".into();
        state.location = "/home/creator/Projects".into();
        state.last_picked_location = state.location.clone();
        state.check = crate::projects::dialogs::NameCheck::Done(
            alcom_core::project_name::TauriProjectDirCheckResult::Ok,
        );
        ws.preview.result = Some(Ok(world.contents.clone()));
        self.dialog = Some(ProjectDialog::Create(state));
    }
}
