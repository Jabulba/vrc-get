/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! The missing-Unity-dependency dialog (ticket #031 Seam B): the old
//! `MissingUnityDependencyDialog` (`lib/unity-dependency.tsx:100`) gating
//! the Unity launch and the manage migration, ported with its Rosetta and
//! libxml2 bodies, the saved-package accordion items and the command
//! blocks. The state machine and the button rules follow
//! `confirmUnityDependencies` (`unity-dependency.tsx:66`).

use crate::{
    app::AppEnv,
    i18n::{Language, LocaleSet, Values},
    manage::render::{icon, recheck_spinner},
    projects::dialogs::{content_shell, footer_row, paragraph, rich},
    projects::icons::Icon,
    projects_view::ProjectsView,
    theme::Theme,
    view_actions::on_view_click,
    widgets::{
        button::{Button, ButtonVariant},
        toast::ToastKind,
    },
};
use alcom_core::{
    config::Libxml2MissingAction,
    error::RustError,
    unity_dependency::{
        MissingUnityDependency,
        libxml2::{Libxml2Solution, SavedLibxml2Package},
    },
};
use gpui::{
    ClickEvent, Context, Div, ElementId, FontWeight, SharedString, Stateful, StyledText, Window,
    div, prelude::*,
};

/// Why the dependency dialog is open — the two
/// `confirmUnityDependencies` call sites (`lib/open-unity.tsx:173` and
/// `app/_main/projects/manage/-unity-migration.tsx:129`).
pub(crate) enum UnityDependencyOrigin {
    /// The ordinary launch; the check runs with the old default
    /// `batchMode: false` and a continue launches the editor.
    Launch { project_path: String },
    /// The manage migration; the check runs with `{ batchMode: true }`
    /// and a continue advances the migration.
    Migration,
}

impl UnityDependencyOrigin {
    /// The old `batchMode` argument: only the migration passes `true`
    /// (Unity runs with `-batchmode` there).
    pub(crate) fn batch_mode(&self) -> bool {
        matches!(self, Self::Migration)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DependencyStep {
    Initial,
    /// The helper asked macOS for an installer. Only a fresh dependency
    /// check can tell us whether the user completed the installation.
    RosettaRequested,
    RosettaRequestFailed,
    StillMissing,
}

/// The dialog's state (`MissingUnityDependencyDialog`'s locals plus the
/// per-item states the old component tree keeps in React state).
pub(crate) struct UnityDependencyDialogState {
    /// Which flow the check gates.
    pub(crate) origin: UnityDependencyOrigin,
    /// The Unity installation under check (`CheckTarget.unityPath`).
    pub(crate) unity_path: String,
    /// Its version, when known (`CheckTarget.unityVersion`).
    pub(crate) unity_version: Option<String>,
    /// What the last check found — drives the body and the title.
    pub(crate) missing: MissingUnityDependency,
    pub(crate) step: DependencyStep,
    pub(crate) rosetta_options_open: bool,
    // Dropping this dialog cancels its callbacks, even if another project
    // immediately opens a new dependency dialog.
    pub(crate) rechecking: Option<gpui::Task<()>>,
    pub(crate) installing_rosetta: Option<gpui::Task<()>>,
    /// The accordion's open item index (radix `type="single"
    /// collapsible`): `None` = all collapsed. The old `defaultValue`
    /// opens the first solution.
    pub(crate) accordion_open: Option<usize>,
    /// The per-solution saved packages (the old `Libxml2SavePackage`'s
    /// `save.data`). The old `forceMount` keeps them while an item is
    /// collapsed; the gpui state lives in the view and is kept the same
    /// way.
    pub(crate) saved_packages: Vec<Option<SavedLibxml2Package>>,
    /// The save mutation's pending solution index (the old
    /// `save.isPending`).
    pub(crate) saving_package: Option<usize>,
}

impl UnityDependencyDialogState {
    /// A fresh dialog for `missing`: the first solution starts open (the
    /// old `defaultValue={solutions[0]?.type}`) and no package is saved.
    pub(crate) fn new(
        origin: UnityDependencyOrigin,
        unity_path: String,
        unity_version: Option<String>,
        missing: MissingUnityDependency,
    ) -> Self {
        let mut state = Self {
            origin,
            unity_path,
            unity_version,
            missing,
            step: DependencyStep::Initial,
            rosetta_options_open: false,
            rechecking: None,
            installing_rosetta: None,
            accordion_open: None,
            saved_packages: Vec::new(),
            saving_package: None,
        };
        state.reset_solutions();
        state
    }

    pub(crate) fn busy(&self) -> bool {
        self.rechecking.is_some() || self.installing_rosetta.is_some()
    }

    pub(crate) fn rosetta_request_finished(&mut self, success: bool) {
        self.installing_rosetta = None;
        self.rosetta_options_open = false;
        self.step = if success {
            DependencyStep::RosettaRequested
        } else {
            DependencyStep::RosettaRequestFailed
        };
    }

    pub(crate) fn rechecked_missing(&mut self, missing: MissingUnityDependency) {
        self.rechecking = None;
        if self.same_type(&missing) {
            self.step = DependencyStep::StillMissing;
            self.rosetta_options_open = matches!(missing, MissingUnityDependency::Rosetta);
        } else {
            self.adopt_missing(missing);
        }
    }

    /// The old `result?.type === missing.type`: the discriminant decides
    /// whether the re-check keeps the dialog on its warning or swaps the
    /// body.
    fn same_type(&self, other: &MissingUnityDependency) -> bool {
        matches!(
            (&self.missing, other),
            (
                MissingUnityDependency::Rosetta,
                MissingUnityDependency::Rosetta
            ) | (
                MissingUnityDependency::Libxml2 { .. },
                MissingUnityDependency::Libxml2 { .. }
            )
        )
    }

    /// Adopts a re-check's fresh missing data. The old flow closed the
    /// dialog (`close("rechecked")`) and let the loop reopen it with the
    /// new props — a fresh component — so every per-solution state
    /// resets here too.
    fn adopt_missing(&mut self, missing: MissingUnityDependency) {
        self.missing = missing;
        self.reset_solutions();
    }

    /// Resets the per-solution states and the accordion default.
    fn reset_solutions(&mut self) {
        let count = self.solutions().map_or(0, <[Libxml2Solution]>::len);
        self.step = DependencyStep::Initial;
        self.rosetta_options_open = false;
        self.saving_package = None;
        self.saved_packages.resize(count, None);
        self.accordion_open = (count > 0).then_some(0);
    }

    /// The libxml2 solutions, when the missing dependency is one.
    pub(crate) fn solutions(&self) -> Option<&[Libxml2Solution]> {
        match &self.missing {
            MissingUnityDependency::Libxml2 { solutions } => Some(solutions),
            MissingUnityDependency::Rosetta => None,
        }
    }

    /// The solution at `index`, for the save button's deb/rpm dispatch.
    pub(crate) fn solution_at(&self, index: usize) -> Option<&Libxml2Solution> {
        self.solutions().and_then(|solutions| solutions.get(index))
    }
}

/// The old `setLibxml2MissingAction`'s core half
/// (`unity-dependency.tsx:87`): the save itself — the failure toast is
/// the caller's (the old helper toasts and returns `false`).
pub(crate) async fn set_libxml2_missing_action(
    env: &AppEnv,
    action: Libxml2MissingAction,
) -> Result<(), RustError> {
    let mut guard = env.config.load_mut().await?;
    guard.libxml2_missing_action = action;
    guard.save().await?;
    Ok(())
}

/// The old `unityDependencyInstallRosetta` command
/// (`vrc-get-gui/src/commands/unity_dependency.rs:40`).
pub(crate) async fn install_rosetta(env: &AppEnv) -> Result<(), RustError> {
    let _entered = env.tokio.enter();
    #[cfg(target_os = "macos")]
    {
        alcom_core::unity_dependency::rosetta::install(&alcom_core::os::UnityDependencyOs).await?;
        Ok(())
    }
    #[cfg(not(target_os = "macos"))]
    {
        Err(RustError::unrecoverable_str("Rosetta is only for macOS"))
    }
}

/// The old `unityDependencySaveLibxml2DebPackage` command
/// (`vrc-get-gui/src/commands/unity_dependency.rs:54`).
pub(crate) async fn save_libxml2_deb_package() -> Result<SavedLibxml2Package, RustError> {
    #[cfg(feature = "libxml2-deb-package")]
    {
        Ok(alcom_core::unity_dependency::libxml2::deb_package::save().await?)
    }
    #[cfg(not(feature = "libxml2-deb-package"))]
    {
        Err(RustError::unrecoverable_str(
            "the .deb package for libxml2 is not built in",
        ))
    }
}

/// The old `unityDependencySaveLibxml2RpmPackage` command
/// (`vrc-get-gui/src/commands/unity_dependency.rs:66`).
pub(crate) async fn save_libxml2_rpm_package() -> Result<SavedLibxml2Package, RustError> {
    #[cfg(feature = "libxml2-rpm-package")]
    {
        Ok(alcom_core::unity_dependency::libxml2::rpm_package::save().await?)
    }
    #[cfg(not(feature = "libxml2-rpm-package"))]
    {
        Err(RustError::unrecoverable_str(
            "the .rpm package for libxml2 is not built in",
        ))
    }
}

/// The dialog's content: the body per missing type, then the footer —
/// Check Installation, Continue Without Unity Dependency, the
/// libxml2-only Always Continue, and Close (`mr-1`).
pub(crate) fn unity_dependency_content(
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    state: &mut UnityDependencyDialogState,
    cx: &mut Context<ProjectsView>,
) -> Div {
    let t = |key: &'static str| locales.t(language, key, &Values::new()).into_owned();

    let body: Div = match &state.missing {
        MissingUnityDependency::Rosetta => rosetta_body(theme, locales, language, state, cx),
        MissingUnityDependency::Libxml2 { solutions } => {
            libxml2_body(theme, locales, language, solutions, state, cx)
        }
    };

    // The old `DialogFooter className="gap-2"`; `footer_row` carries the
    // gap. The check button's old spinner lives inside the label span —
    // the gpui Button's leading icon slot is the counterpart.
    let mut check = Button::new(
        "alcom-projects-unity-dependency-recheck",
        t("general:button:check installation"),
    )
    .disabled(state.busy());
    if state.rechecking.is_some() {
        check = check.icon(recheck_spinner(theme));
    }
    let check = check
        .on_click(cx.listener(|this, _: &ClickEvent, _: &mut Window, cx| {
            this.unity_dependency_recheck(cx);
        }))
        .build(theme);
    let continue_button = Button::new(
        "alcom-projects-unity-dependency-continue",
        t("projects:dialog:continue without unity dependency"),
    )
    .on_click(cx.listener(|this, _: &ClickEvent, _: &mut Window, cx| {
        this.unity_dependency_continue(cx);
    }))
    .build(theme);

    let mut buttons: Vec<_> = vec![check, continue_button];
    if matches!(state.missing, MissingUnityDependency::Libxml2 { .. }) {
        // The old `extraButtons`: "Unity can be launched as-is even if
        // saving failed" (`unity-dependency.tsx:138`).
        buttons.push(
            Button::new(
                "alcom-projects-unity-dependency-always-continue",
                t("projects:dialog:dont ask again"),
            )
            .on_click(cx.listener(|this, _: &ClickEvent, _: &mut Window, cx| {
                this.unity_dependency_always_continue(cx);
            }))
            .build(theme),
        );
    }
    buttons.push(
        Button::new(
            "alcom-projects-unity-dependency-close",
            t("general:button:close"),
        )
        .on_click(cx.listener(|this, _: &ClickEvent, _: &mut Window, cx| {
            this.unity_dependency_close(cx);
        }))
        .build(theme)
        // The old Close button carries `mr-1`.
        .mr(theme.spacing.sp_1),
    );

    content_shell(theme, body, footer_row(theme, buttons))
}

/// The old `RosettaBody` (`unity-dependency.tsx:179`).
fn rosetta_body(
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    state: &UnityDependencyDialogState,
    cx: &mut Context<ProjectsView>,
) -> Div {
    let spacing = &theme.spacing;
    let mut body = div().child(paragraph(
        theme,
        rich(
            theme,
            locales,
            language,
            "projects:dialog:rosetta required description",
            &Values::new(),
        ),
    ));
    if state.step == DependencyStep::StillMissing {
        // The old `stillMissing` warning inside its `div.mt-2`.
        body = body.child(div().mt(spacing.sp_2).child(warning_row(
            theme,
            locales,
            language,
            "projects:dialog:rosetta still not installed",
        )));
    }
    body = body.child(
        Button::new(
            "alcom-projects-unity-dependency-install-rosetta",
            locales
                .t(language, "projects:dialog:install rosetta", &Values::new())
                .into_owned(),
        )
        .disabled(state.busy())
        .on_click(cx.listener(|this, _: &ClickEvent, _: &mut Window, cx| {
            this.unity_dependency_install_rosetta(cx);
        }))
        .build(theme)
        // The old `className={"mt-2"}`; the block flow keeps the button
        // at its intrinsic width.
        .mt(spacing.sp_2)
        .self_start(),
    );
    body
}

/// The old `Libxml2Body` (`unity-dependency.tsx:209`).
fn libxml2_body(
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    solutions: &[Libxml2Solution],
    state: &UnityDependencyDialogState,
    cx: &mut Context<ProjectsView>,
) -> Div {
    let spacing = &theme.spacing;
    let mut body = div().flex().flex_col().gap(spacing.sp_2);
    // The old description switches on the workarounds' presence.
    let description_key = if solutions.is_empty() {
        "projects:dialog:libxml2 required description without workarounds"
    } else {
        "projects:dialog:libxml2 required description"
    };
    body = body.child(paragraph(
        theme,
        rich(theme, locales, language, description_key, &Values::new()),
    ));
    if state.step == DependencyStep::StillMissing {
        body = body.child(warning_row(
            theme,
            locales,
            language,
            "projects:dialog:libxml2 still not installed",
        ));
    }
    // The old radix `Accordion type="single" collapsible`.
    for index in 0..solutions.len() {
        body = body.child(solution_item(
            theme, locales, language, solutions, index, state, cx,
        ));
    }
    body
}

pub(crate) fn solution_title(solution: &Libxml2Solution) -> (&'static str, Values) {
    // The title per solution (the old `Libxml2SolutionView` switch's
    // `title` props).
    match solution {
        Libxml2Solution::PacmanLibxml2Legacy => (
            "projects:dialog:libxml2 install package title",
            Values::new().var("package", "libxml2-legacy"),
        ),
        Libxml2Solution::DnfCompatPackage { package } => (
            "projects:dialog:libxml2 install package title",
            Values::new().var("package", package.clone()),
        ),
        Libxml2Solution::DebPackage => (
            "projects:dialog:libxml2 symlink deb package title",
            Values::new(),
        ),
        Libxml2Solution::RpmPackage => (
            "projects:dialog:libxml2 symlink rpm package title",
            Values::new(),
        ),
        Libxml2Solution::Bundled => ("projects:dialog:libxml2 bundled title", Values::new()),
        Libxml2Solution::ManualSymlink { .. } => (
            "projects:dialog:libxml2 create symlink title",
            Values::new(),
        ),
    }
}

pub(crate) fn package_command(solution: &Libxml2Solution) -> Option<(&str, String)> {
    match solution {
        Libxml2Solution::PacmanLibxml2Legacy => {
            Some(("libxml2-legacy", "sudo pacman -S libxml2-legacy".to_owned()))
        }
        Libxml2Solution::DnfCompatPackage { package } => {
            Some((package, format!("sudo dnf install {package}")))
        }
        _ => None,
    }
}

/// One accordion item: the trigger row plus the open item's content.
/// The old `Libxml2SolutionItem` (`unity-dependency.tsx:330`) keeps the
/// content mounted while closed (`forceMount`) to preserve the saved
/// package; the gpui state lives in the view, and the grid-rows
/// transition has no gpui counterpart — the content simply appears.
fn solution_item(
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    solutions: &[Libxml2Solution],
    index: usize,
    state: &UnityDependencyDialogState,
    cx: &mut Context<ProjectsView>,
) -> Stateful<Div> {
    let spacing = &theme.spacing;
    let colors = &theme.colors;
    let solution = &solutions[index];
    let (title_key, values) = solution_title(solution);
    let open = state.accordion_open == Some(index);

    let mut item = div()
        .id(ElementId::Name(SharedString::from(format!(
            "alcom-projects-unity-dependency-solution-{index}"
        ))))
        .flex()
        .flex_col();
    // The old `border-b last:border-b-0`.
    if index + 1 < solutions.len() {
        item = item.border_b(spacing.h_px).border_color(colors.border);
    }

    // The trigger (`py-2` over the shadcn `py-4`, `flex-1 items-start
    // justify-between gap-4`, `font-medium`, `hover:underline`) with the
    // chevron — the old `rotate-180` has no gpui counterpart, so the
    // direction flips like the manage screen's disclosures do.
    let weak = cx.entity().downgrade();
    let trigger = div()
        .id(ElementId::Name(SharedString::from(format!(
            "alcom-projects-unity-dependency-solution-{index}-trigger"
        ))))
        .flex()
        .flex_row()
        .items_start()
        .justify_between()
        .gap(spacing.sp_4)
        .rounded(theme.radii.md)
        .py(spacing.sp_2)
        .cursor_pointer()
        .hover(|style| style.underline())
        // The accordion toggle is a root-entity method (the dialog state
        // lives on the root entity): the view-level click core.
        .on_click(on_view_click(&weak, move |view, _, cx| {
            view.unity_dependency_toggle_solution(index, cx);
        }))
        .child(
            div()
                .flex_1()
                .font_weight(FontWeight::MEDIUM)
                .text_size(theme.typography.base)
                .child(rich(theme, locales, language, title_key, &values)),
        )
        .child(icon(
            if open {
                Icon::ChevronUp
            } else {
                Icon::ChevronDown
            },
            colors.muted_foreground,
            spacing.sp_4,
        ));
    item = item.child(trigger);

    if open {
        item = item.child(solution_content(
            theme, locales, language, solutions, index, state, cx,
        ));
    }
    item
}

/// The open accordion item's content (`unity-dependency.tsx:255`'s
/// switch): the wrapper is the old `flex flex-col gap-1 pb-4 text-sm`.
fn solution_content(
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    solutions: &[Libxml2Solution],
    index: usize,
    state: &UnityDependencyDialogState,
    cx: &mut Context<ProjectsView>,
) -> Div {
    let spacing = &theme.spacing;
    let solution = &solutions[index];
    let mut content = div()
        .flex()
        .flex_col()
        .gap(spacing.sp_1)
        .pb(spacing.sp_4)
        .text_size(theme.typography.sm);

    match solution {
        Libxml2Solution::PacmanLibxml2Legacy | Libxml2Solution::DnfCompatPackage { .. } => {
            let (package, command) = package_command(solution).unwrap();
            let tool = if matches!(solution, Libxml2Solution::PacmanLibxml2Legacy) {
                "pacman"
            } else {
                "dnf"
            };
            content = content
                .child(install_package_text(theme, locales, language, package))
                .child(command_block(
                    theme,
                    locales,
                    language,
                    &format!("alcom-projects-unity-dependency-{tool}-{index}"),
                    &command,
                    cx,
                ));
        }
        Libxml2Solution::DebPackage | Libxml2Solution::RpmPackage => {
            content = content.child(save_package(theme, locales, language, index, state, cx));
        }
        Libxml2Solution::Bundled => {
            let t = |key: &'static str| locales.t(language, key, &Values::new()).into_owned();
            content = content
                .child(sm_text(
                    theme,
                    rich(
                        theme,
                        locales,
                        language,
                        "projects:dialog:libxml2 bundled",
                        &Values::new(),
                    ),
                ))
                .child(warning_row(
                    theme,
                    locales,
                    language,
                    "projects:dialog:libxml2 bundled warning",
                ))
                .child(
                    Button::new(
                        "alcom-projects-unity-dependency-use-bundled",
                        t("projects:dialog:button:use bundled libxml2"),
                    )
                    .on_click(cx.listener(|this, _: &ClickEvent, _: &mut Window, cx| {
                        this.unity_dependency_use_bundled(cx);
                    }))
                    .build(theme)
                    // The old `className={"self-start"}`.
                    .self_start(),
                );
        }
        Libxml2Solution::ManualSymlink { command } => {
            content = content
                .child(sm_text(
                    theme,
                    rich(
                        theme,
                        locales,
                        language,
                        "projects:dialog:libxml2 create symlink",
                        &Values::new(),
                    ),
                ))
                .child(command_block(
                    theme,
                    locales,
                    language,
                    &format!("alcom-projects-unity-dependency-symlink-{index}"),
                    command,
                    cx,
                ));
        }
    }
    content
}

/// The old `Libxml2InstallPackage`'s paragraph
/// (`unity-dependency.tsx:378`).
fn install_package_text(
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    package: &str,
) -> Div {
    sm_text(
        theme,
        rich(
            theme,
            locales,
            language,
            "projects:dialog:libxml2 install package",
            &Values::new().var("package", package),
        ),
    )
}

/// The old `Libxml2SavePackage` (`unity-dependency.tsx:387`): the
/// description, then the save button — or, once saved, the install
/// command.
fn save_package(
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    index: usize,
    state: &UnityDependencyDialogState,
    cx: &mut Context<ProjectsView>,
) -> Div {
    let spacing = &theme.spacing;
    let t = |key: &'static str| locales.t(language, key, &Values::new()).into_owned();
    let mut content = div().flex().flex_col().gap(spacing.sp_1);
    content = content.child(sm_text(
        theme,
        rich(
            theme,
            locales,
            language,
            "projects:dialog:libxml2 symlink package",
            &Values::new(),
        ),
    ));
    match state
        .saved_packages
        .get(index)
        .and_then(|saved| saved.as_ref())
    {
        None => {
            let saving = state.saving_package == Some(index);
            content = content.child(
                Button::new(
                    ElementId::Name(SharedString::from(format!(
                        "alcom-projects-unity-dependency-save-{index}"
                    ))),
                    t("projects:dialog:button:save package"),
                )
                .disabled(saving)
                .on_click(
                    cx.listener(move |this, _: &ClickEvent, _: &mut Window, cx| {
                        this.unity_dependency_save_package(index, cx);
                    }),
                )
                .build(theme)
                // The old `className={"self-start"}`.
                .self_start(),
            );
        }
        Some(saved) => {
            content = content
                .child(sm_text(
                    theme,
                    rich(
                        theme,
                        locales,
                        language,
                        "projects:dialog:libxml2 install saved package",
                        &Values::new(),
                    ),
                ))
                .child(command_block(
                    theme,
                    locales,
                    language,
                    &format!("alcom-projects-unity-dependency-saved-{index}"),
                    saved.install_command(),
                    cx,
                ));
        }
    }
    content
}

/// The old `CommandBlock` (`unity-dependency.tsx:418`): the `code`
/// element beside the ghost copy button. The `code` is `px-2 py-2
/// compact:py-1.5` (unity-dependency.tsx:428): the horizontal padding
/// stays 8px, the vertical shrinks 8px → 6px under compact. gpui has no
/// `break-all`; the command wraps on words instead (documented
/// deviation).
fn command_block(
    theme: &Theme,
    locales: &LocaleSet,
    language: Language,
    id_suffix: &str,
    command: &str,
    cx: &mut Context<ProjectsView>,
) -> Div {
    let spacing = &theme.spacing;
    let colors = &theme.colors;
    let weak = cx.entity().downgrade();
    let copied = command.to_string();
    let copied_toast = copied.clone();
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap(spacing.sp_2)
        .child(
            div()
                .flex_grow_1()
                .whitespace_normal()
                .bg(colors.secondary)
                .text_color(colors.secondary_foreground)
                .px(spacing.sp_2)
                .py(if theme.compact {
                    spacing.sp_1_5
                } else {
                    spacing.sp_2
                })
                .rounded(theme.radii.sm)
                .text_size(theme.typography.sm)
                .child(copied),
        )
        .child(
            Button::new(
                ElementId::Name(SharedString::from(format!(
                    "alcom-projects-unity-dependency-copy-{id_suffix}"
                ))),
                locales
                    .t(language, "general:button:copy", &Values::new())
                    .into_owned(),
            )
            .variant(ButtonVariant::Ghost)
            .on_click(on_view_click(&weak, move |view, _, cx| {
                // The old fire-and-forget `void
                // navigator.clipboard.writeText(command)` beside the
                // toast — no await in between.
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(copied_toast.clone()));
                view.push_toast(
                    ToastKind::Normal,
                    view.tr("projects:toast:command copied"),
                    cx,
                );
            }))
            .build(theme),
        )
}

/// The old `WarningMessage` row (the manage re-check dialogs' port of
/// it): the `CircleAlert` icon beside a `text-sm` paragraph.
fn warning_row(theme: &Theme, locales: &LocaleSet, language: Language, key: &'static str) -> Div {
    div()
        .flex()
        .flex_row()
        .gap(theme.spacing.sp_2)
        .child(div().flex_shrink_0().child(icon(
            Icon::CircleAlert,
            theme.colors.warning,
            theme.spacing.sp_5,
        )))
        .child(
            div()
                .text_size(theme.typography.sm)
                .whitespace_normal()
                .child(rich(theme, locales, language, key, &Values::new())),
        )
}

/// A `text-sm` paragraph inside the accordion content: the old `<p>`
/// inherits the wrapper's `text-sm`; the explicit size keeps the
/// `whitespace_normal` wrapping the same way the warning row does.
fn sm_text(theme: &Theme, rich: StyledText) -> Div {
    div()
        .text_size(theme.typography.sm)
        .whitespace_normal()
        .child(rich)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn libxml2(solutions: Vec<Libxml2Solution>) -> MissingUnityDependency {
        MissingUnityDependency::Libxml2 { solutions }
    }

    fn state(missing: MissingUnityDependency) -> UnityDependencyDialogState {
        UnityDependencyDialogState::new(
            UnityDependencyOrigin::Launch {
                project_path: "/p".into(),
            },
            "/u".into(),
            None,
            missing,
        )
    }

    #[test]
    fn new_opens_the_first_solution_and_reserves_its_slot() {
        // The old `defaultValue={solutions[0]?.type}`.
        let state = state(libxml2(vec![
            Libxml2Solution::DebPackage,
            Libxml2Solution::Bundled,
        ]));
        assert_eq!(state.accordion_open, Some(0));
        assert_eq!(state.saved_packages.len(), 2);
        assert!(state.saved_packages.iter().all(Option::is_none));
        assert_eq!(state.step, DependencyStep::Initial);
        assert!(!state.busy());
        assert_eq!(state.saving_package, None);
    }

    #[test]
    fn new_without_solutions_starts_collapsed() {
        let empty = state(libxml2(Vec::new()));
        assert_eq!(empty.accordion_open, None);
        assert!(empty.saved_packages.is_empty());

        let rosetta = state(MissingUnityDependency::Rosetta);
        assert_eq!(rosetta.accordion_open, None);
        assert!(rosetta.saved_packages.is_empty());
        assert_eq!(rosetta.solution_at(0), None);
    }

    #[test]
    fn batch_mode_only_for_the_migration() {
        // The old `{ batchMode: true }` in `-unity-migration.tsx` only.
        assert!(!state(libxml2(Vec::new())).origin.batch_mode());
        let migration = UnityDependencyDialogState::new(
            UnityDependencyOrigin::Migration,
            "/u".into(),
            None,
            MissingUnityDependency::Rosetta,
        );
        assert!(migration.origin.batch_mode());
    }

    #[test]
    fn same_type_compares_the_discriminant_only() {
        // The old `result?.type === missing.type`: the solutions'
        // contents do not matter, only the missing type.
        let dialog = state(libxml2(vec![Libxml2Solution::Bundled]));
        assert!(dialog.same_type(&libxml2(Vec::new())));
        assert!(dialog.same_type(&libxml2(vec![Libxml2Solution::DebPackage])));
        assert!(!dialog.same_type(&MissingUnityDependency::Rosetta));

        let rosetta = state(MissingUnityDependency::Rosetta);
        assert!(rosetta.same_type(&MissingUnityDependency::Rosetta));
        assert!(!rosetta.same_type(&libxml2(Vec::new())));
    }

    #[test]
    fn rosetta_retry_clears_the_warning_and_does_not_leak_into_other_dependencies() {
        let mut dialog = state(MissingUnityDependency::Rosetta);
        dialog.rechecked_missing(MissingUnityDependency::Rosetta);
        assert_eq!(dialog.step, DependencyStep::StillMissing);
        assert!(dialog.rosetta_options_open);

        dialog.rosetta_request_finished(true);
        assert_eq!(dialog.step, DependencyStep::RosettaRequested);
        assert!(!dialog.rosetta_options_open);

        dialog.rechecked_missing(MissingUnityDependency::Rosetta);
        dialog.rechecked_missing(libxml2(vec![Libxml2Solution::Bundled]));
        assert_eq!(dialog.step, DependencyStep::Initial);
        assert!(!dialog.rosetta_options_open);
        assert_eq!(dialog.accordion_open, Some(0));
    }

    #[test]
    fn adopt_missing_resets_the_per_solution_state() {
        // The old flow closed and reopened the dialog with the fresh
        // props (`close("rechecked")` + the loop), so a fresh component
        // state: everything per-solution resets, the first item reopens.
        let mut dialog = state(libxml2(vec![
            Libxml2Solution::DebPackage,
            Libxml2Solution::Bundled,
        ]));
        dialog.accordion_open = None;
        dialog.step = DependencyStep::StillMissing;
        dialog.saving_package = Some(1);
        dialog.adopt_missing(libxml2(vec![Libxml2Solution::RpmPackage]));
        assert_eq!(dialog.accordion_open, Some(0));
        assert_eq!(dialog.step, DependencyStep::Initial);
        assert_eq!(dialog.saving_package, None);
        assert_eq!(dialog.saved_packages.len(), 1);
        assert!(dialog.saved_packages[0].is_none());
        assert_eq!(dialog.solution_at(0), Some(&Libxml2Solution::RpmPackage));
    }
}
