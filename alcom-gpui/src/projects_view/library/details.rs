// SPDX-License-Identifier: MPL-2.0

//! Local details for the active Split selection. Only Manage fetches repositories.

use super::*;
use crate::manage::rows::{PackageLatestInfo, combine_packages_and_project_details};
use alcom_core::{
    dto::TauriPackage,
    operations::{
        packages::get_repositories_info,
        project::{TauriProjectDetails, get_project_details},
    },
};

#[derive(Default)]
pub(super) struct Details {
    pub path: String,
    pub installed: Option<usize>,
    pub updates: Option<usize>,
    pub arguments: Option<String>,
}

impl Details {
    pub fn packages_label(&self) -> String {
        let Some(installed) = self.installed else {
            return "View installed packages and updates".into();
        };
        match self.updates {
            None => format!("{installed} installed"),
            Some(0) => format!("{installed} installed · Up to date"),
            Some(1) => format!("{installed} installed · 1 update available"),
            Some(n) => format!("{installed} installed · {n} updates available"),
        }
    }

    pub(super) async fn load(env: AppEnv, path: String) -> Self {
        let arguments = get_custom_unity_args(&env.io, path.clone())
            .await
            .ok()
            .map(|args| {
                args.or_else(|| env.config.get().default_unity_arguments.clone())
                    .filter(|args| !args.is_empty())
                    .map(|args| args.join(" "))
                    .unwrap_or_else(|| "Unity defaults".into())
            });
        let mut summary = Self {
            path,
            arguments,
            ..Self::default()
        };
        if let Ok(project) = get_project_details(summary.path.clone()).await {
            summary.installed = Some(project.installed_packages.len());
            summary.updates = cached_updates(&env, &project).await;
        }
        summary
    }
}

async fn cached_updates(env: &AppEnv, project: &TauriProjectDetails) -> Option<usize> {
    env.packages.get()?;
    let repositories = get_repositories_info(&env.settings, &env.config, &env.io)
        .await
        .ok()?;
    let packages = env
        .packages
        .get()?
        .packages()
        .iter()
        .map(TauriPackage::new)
        .collect::<Vec<_>>();
    let rows = combine_packages_and_project_details(
        &packages,
        Some(project),
        &repositories.hidden_user_repositories,
        repositories.hide_local_user_packages,
        &repositories.user_repositories,
        repositories.show_prerelease_packages,
    );
    Some(
        rows.iter()
            .filter(|row| matches!(row.stable_latest, PackageLatestInfo::Upgradable { .. }))
            .count(),
    )
}

impl Library {
    pub(in crate::projects_view) fn invalidate_details(&mut self) {
        self.details_task = None;
        self.details = Details::default();
    }
}

impl ProjectsView {
    pub(in crate::projects_view) fn load_library_details(&mut self, cx: &mut Context<Self>) {
        let path = if self.native_library_open() && self.library.prefs.view == LibraryView::Split {
            self.library
                .current(&self.library_projects())
                .filter(|p| p.is_valid() && p.is_exists())
                .map(|p| p.path().to_owned())
        } else {
            None
        };
        if path.as_deref().unwrap_or_default() == self.library.details.path {
            return;
        }
        self.library.invalidate_details();
        let Some(path) = path else { return };
        self.library.details.path = path.clone();
        let env = self.env.clone();
        // Dropping the last task cancels its pending delivery when the selection changes.
        self.library.details_task = Some(cx.spawn(async move |view, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(120))
                .await;
            let runtime = env.tokio.clone();
            let Ok(summary) = runtime.spawn(Details::load(env, path)).await else {
                return;
            };
            let _ = view.update(cx, |view, cx| {
                if view.library.details.path == summary.path {
                    view.library.details = summary;
                    cx.notify();
                }
            });
        }));
    }
}
