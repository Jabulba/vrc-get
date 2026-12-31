// SPDX-License-Identifier: MPL-2.0

use super::*;

#[derive(Clone, Copy)]
enum Action {
    Open,
    CopyPath,
    CopyId,
    Remove,
}

impl ProjectsView {
    pub(super) fn open_local_menu(
        &mut self,
        path: &str,
        position: Point<Pixels>,
        projects: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        self.packages.as_mut().unwrap().local.menu = Some(local::Menu {
            path: path.to_owned(),
            position,
            projects,
            focus,
        });
        cx.notify();
    }

    fn local_action(&mut self, action: Action, cx: &mut Context<Self>) {
        let screen = self.packages.as_mut().unwrap();
        let Some(menu) = screen.local.menu.take() else {
            return;
        };
        cx.notify();
        let Some(pkg) = screen
            .user_packages_load_state()
            .data()
            .and_then(|folders| folders.iter().find(|p| p.path == menu.path))
        else {
            return;
        };
        match action {
            Action::Open => self.menu_open_directory(menu.path),
            Action::CopyPath => {
                self.copy_local(menu.path, self.language.ui("local.folder_path_copied"), cx)
            }
            Action::CopyId => {
                let id = pkg.package.name.clone();
                self.copy_local(id, self.language.ui("common.package_id_copied"), cx);
            }
            Action::Remove => {
                screen.open_remove_user_package(display_name(pkg).to_owned(), menu.path)
            }
        }
    }

    pub(in crate::projects_view) fn local_menu(
        &self,
        c: Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let screen = self.packages.as_ref()?;
        let menu = screen.local.menu.as_ref()?;
        let projects = eligible_projects(&self.state);
        let results = screen.local_results(&projects);
        let row = results
            .rows
            .iter()
            .find(|row| row.folder.path == menu.path)?;
        let bounds = window.viewport_size();
        let width = px(234.).min(bounds.width - px(12.));
        let mut titles = HashMap::new();
        if menu.projects {
            for project in &row.available {
                *titles.entry(collection::title(project)).or_insert(0usize) += 1;
            }
        }
        let height = if !menu.projects {
            163.
        } else if titles.len() != row.available.len() {
            415.
        } else {
            (43. + 34. * row.available.len() as f32).min(415.)
        };
        let height = px(height).min(bounds.height - px(14.));
        let right = menu.position.x + px(if menu.projects { 64. } else { 19. });
        let x = (right - width).clamp(px(6.), (bounds.width - width - px(6.)).max(px(6.)));
        let gap = px(if menu.projects { 22. } else { 25. });
        let y = if menu.position.y + gap + height > bounds.height {
            menu.position.y - height - gap
        } else {
            menu.position.y + gap
        };
        let mut panel = column()
            .id("local-menu")
            .absolute()
            .top(y.max(px(6.)))
            .left(x)
            .focus_scope(&menu.focus)
            .role(gpui::Role::Menu)
            .aria_label(c.language.ui("local.user_package_actions"))
            .occlude()
            .rounded(px(12.))
            .w(width)
            .max_h(height)
            .border_1()
            .border_color(c.border)
            .bg(c.card)
            .shadow_lg()
            .p(px(6.))
            .overflow_y_scroll()
            .scroll_controls(&self.library.navigation.dialog_scroll)
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.packages.as_mut().unwrap().local.menu = None;
                cx.notify();
            }))
            .on_key_down(cx.listener(|this, e: &gpui::KeyDownEvent, _, cx| {
                if e.keystroke.key == "escape" {
                    this.packages.as_mut().unwrap().local.menu = None;
                    cx.notify();
                    cx.stop_propagation();
                }
            }));
        let entry = |icon: Icon, text: &str, danger: bool| {
            let ink = if danger { c.danger } else { c.text };
            line()
                .h(px(34.))
                .gap(px(11.))
                .flex_shrink_0()
                .px(px(12.))
                .rounded(px(7.))
                .text_color(ink)
                .font_weight(FontWeight::MEDIUM)
                .text_size(px(14.))
                .cursor_pointer()
                .hover(move |d| d.bg(c.hover))
                .child(mark(icon, 16., ink))
                .child(div().min_w_0().truncate().child(text.to_owned()))
        };
        if menu.projects {
            panel = panel.child(
                line()
                    .h(px(29.))
                    .px(px(10.))
                    .text_color(c.dim)
                    .text_size(px(11.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .flex_shrink_0()
                    .child(c.language.ui("local.choose_a_project")),
            );
            for (i, p) in row.available.iter().enumerate() {
                let path = p.path().to_owned();
                let folder = menu.path.clone();
                let title = collection::title(p);
                let mut option = entry(self.kind(p).0, title, false);
                if titles[title] > 1 {
                    // Two projects can have both the same display and folder name.
                    option = column()
                        .flex_shrink_0()
                        .px(px(12.))
                        .py(px(6.))
                        .rounded(px(7.))
                        .cursor_pointer()
                        .hover(move |d| d.bg(c.hover))
                        .child(div().text_size(px(14.)).child(title.to_owned()))
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(c.sub)
                                .child(path.clone()),
                        );
                }
                panel = panel.child(
                    option
                        .id(("local-install", i))
                        .control(title.to_owned(), c)
                        .role(gpui::Role::MenuItem)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.manage_local(&folder, path.clone(), true, cx)
                        })),
                );
            }
        } else {
            for (action, icon, title) in [
                (
                    Action::Open,
                    Icon::FolderOpen,
                    c.language.ui("common.open_folder"),
                ),
                (
                    Action::CopyPath,
                    Icon::Copy,
                    c.language.ui("local.copy_path"),
                ),
                (
                    Action::CopyId,
                    Icon::Package,
                    c.language.ui("local.copy_package_id"),
                ),
                (
                    Action::Remove,
                    Icon::Unplug,
                    c.language.ui("projects.remove_from_list"),
                ),
            ] {
                let remove = matches!(action, Action::Remove);
                if remove {
                    panel = panel.child(div().flex_shrink_0().my(px(6.)).h(px(1.)).bg(c.border));
                }
                panel = panel.child(
                    entry(icon, title, remove)
                        .id(title)
                        .control(title, c)
                        .role(gpui::Role::MenuItem)
                        .on_click(cx.listener(move |this, _, _, cx| this.local_action(action, cx))),
                );
            }
        }
        Some(
            div()
                .id("local-popover")
                .absolute()
                .inset_0()
                .occlude()
                .child(panel),
        )
    }
}
