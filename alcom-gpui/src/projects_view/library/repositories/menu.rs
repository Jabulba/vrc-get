// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::packages::sources::Menu;

pub(super) struct DragSource {
    pub id: String,
}
struct Ghost(String, Palette);

impl Render for Ghost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let c = self.1;
        line()
            .bg(c.card)
            .text_color(c.text)
            .text_size(px(14.))
            .border_1()
            .border_color(c.accent)
            .p(px(12.))
            .rounded(px(10.))
            .gap(px(8.))
            .shadow_lg()
            .child(mark(Icon::GripVertical, 16., c.accent))
            .child(self.0.clone())
    }
}

#[derive(Clone, Copy)]
enum Action {
    Url,
    Id,
    Up,
    Down,
    Remove,
}

impl ProjectsView {
    pub(super) fn source_grip(
        &self,
        row: Source<'_>,
        c: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let handle = self.packages.as_ref().unwrap().sources.handles[row.id].clone();
        let id = row.id.to_owned();
        let menu_id = id.clone();
        let name = row.name.to_owned();
        line()
            .id(SharedString::from(format!("grip-{id}")))
            .track_focus(&handle.clone().tab_stop(true))
            .role(gpui::Role::Button)
            .aria_label(c.language.message(
                "repositories.reorder",
                Values::new().var("name", name.to_string()),
            ))
            .w(px(19.))
            .h(px(32.))
            .flex_shrink_0()
            .cursor_grab()
            .rounded(px(5.))
            .justify_center()
            .focus(move |d| d.bg(c.tint))
            .hover(move |d| d.bg(c.hover))
            .child(mark(Icon::GripVertical, 17., c.dim))
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                handle.focus(window, cx)
            })
            .on_drag(DragSource { id: id.clone() }, move |_, _, _, cx| {
                cx.new(|_| Ghost(name.clone(), c))
            })
            .on_click(cx.listener(move |this, e: &gpui::ClickEvent, w, cx| {
                this.open_source_menu(&menu_id, e.position(), true, w, cx)
            }))
            .on_key_down(cx.listener(move |this, e: &gpui::KeyDownEvent, _, cx| {
                let key = e.keystroke.key.as_str();
                if matches!(key, "up" | "down") {
                    this.packages
                        .as_mut()
                        .unwrap()
                        .move_relative(&id, key == "down");
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
    }

    pub(super) fn open_source_menu(
        &mut self,
        id: &str,
        position: Point<Pixels>,
        moves_only: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        self.packages.as_mut().unwrap().sources.menu = Some(Menu {
            id: id.to_owned(),
            position,
            moves_only,
            focus,
        });
        cx.notify();
    }

    pub(super) fn copy_source(
        &mut self,
        value: String,
        message: &'static str,
        cx: &mut Context<Self>,
    ) {
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(value));
        self.push_toast(ToastKind::Success, message, cx);
    }

    fn source_action(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        let screen = self.packages.as_mut().unwrap();
        let Some(menu) = screen.sources.menu.take() else {
            return;
        };
        cx.notify();
        let Some(row) = screen.groups().find(&menu.id) else {
            return;
        };
        match action {
            Action::Url => {
                if let Some(url) = row.url.map(str::to_owned) {
                    self.copy_source(
                        url,
                        self.language.ui("repositories.repository_url_copied"),
                        cx,
                    );
                }
            }
            Action::Id => self.copy_source(
                menu.id,
                self.language.ui("repositories.repository_id_copied"),
                cx,
            ),
            Action::Up | Action::Down => {
                screen.move_relative(&menu.id, matches!(action, Action::Down));
                if let Some(handle) = screen.sources.handles.get(&menu.id) {
                    handle.focus(window, cx);
                }
            }
            Action::Remove => {
                if let Some(pos) = row.position
                    && let Some(info) = screen.repos_load_state().data()
                {
                    screen.open_remove_repo(
                        row.name.to_owned(),
                        info.user_repositories[pos].index,
                        menu.id,
                    );
                }
            }
        }
    }

    pub(in crate::projects_view) fn repository_menu(
        &self,
        c: Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let screen = self.packages.as_ref()?;
        let menu = screen.sources.menu.as_ref()?;
        let groups = screen.groups();
        let row = groups.find(&menu.id)?;
        let index = groups.custom.iter().position(|r| r.id == row.id);
        let editable = !screen.repository_busy();
        let height = if index.is_some() && !menu.moves_only {
            210.
        } else {
            82.
        };
        let bounds = window.viewport_size();
        let x = if menu.moves_only {
            menu.position.x - px(10.)
        } else {
            menu.position.x - px(215.)
        };
        let y = if menu.position.y + px(height + 31.) > bounds.height {
            menu.position.y - px(height + 25.)
        } else {
            menu.position.y + px(25.)
        };
        let mut panel = column()
            .id("source-menu")
            .role(gpui::Role::Menu)
            .aria_label(c.language.ui("repositories.repository_actions"))
            .absolute()
            .top(y.max(px(6.)))
            .left(x.min(bounds.width - px(240.)).max(px(6.)))
            .focus_scope(&menu.focus)
            .occlude()
            .rounded(px(12.))
            .w(px(234.))
            .border_1()
            .border_color(c.border)
            .bg(c.card)
            .shadow_lg()
            .p(px(6.))
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.packages.as_mut().unwrap().sources.menu = None;
                cx.notify();
            }))
            .on_key_down(cx.listener(|this, e: &gpui::KeyDownEvent, window, cx| {
                match e.keystroke.key.as_str() {
                    "escape" => {
                        this.packages.as_mut().unwrap().sources.menu = None;
                        cx.notify();
                    }
                    "up" | "down" => {
                        let Some(menu) =
                            this.packages.as_ref().and_then(|s| s.sources.menu.as_ref())
                        else {
                            return;
                        };
                        let up = e.keystroke.key == "up";
                        if !menu.moves_only {
                            return navigation::move_focus(Some(&menu.focus), up, window, cx);
                        }
                        this.source_action(if up { Action::Up } else { Action::Down }, window, cx);
                    }
                    _ => return,
                }
                cx.stop_propagation();
            }));
        let entry = |action: Action,
                     glyph: Icon,
                     label: &'static str,
                     enabled: bool,
                     cx: &mut Context<Self>| {
            let ink = if matches!(action, Action::Remove) {
                c.danger
            } else {
                c.text
            };
            line()
                .id(label)
                .control(label, c)
                .role(gpui::Role::MenuItem)
                .when(!enabled, |d| d.unavailable(c.language))
                .h(px(34.))
                .gap(px(11.))
                .px(px(12.))
                .rounded(px(7.))
                .text_color(ink)
                .font_weight(FontWeight::MEDIUM)
                .text_size(px(14.))
                .child(mark(glyph, 16., ink))
                .child(label)
                .when(!enabled, |d| d.opacity(0.41))
                .when(enabled, |d| {
                    d.cursor_pointer()
                        .hover(move |d| d.bg(c.hover))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.source_action(action, window, cx)
                        }))
                })
        };
        let divider = || div().my(px(6.)).h(px(1.)).bg(c.border);
        if !menu.moves_only {
            panel = panel
                .child(entry(
                    Action::Url,
                    Icon::Link,
                    c.language.ui("repositories.copy_url"),
                    row.url.is_some(),
                    cx,
                ))
                .child(entry(
                    Action::Id,
                    Icon::Copy,
                    c.language.ui("repositories.copy_id"),
                    true,
                    cx,
                ));
        }
        if let Some(pos) = index {
            panel = panel
                .when(!menu.moves_only, |d| d.child(divider()))
                .child(entry(
                    Action::Up,
                    Icon::ArrowUp,
                    c.language.ui("common.move_up"),
                    editable && pos > 0,
                    cx,
                ))
                .child(entry(
                    Action::Down,
                    Icon::ArrowDown,
                    c.language.ui("common.move_down"),
                    editable && pos + 1 < groups.custom.len(),
                    cx,
                ));
            if !menu.moves_only {
                panel = panel.child(divider()).child(entry(
                    Action::Remove,
                    Icon::Trash2,
                    c.language.ui("common.remove_repository"),
                    editable,
                    cx,
                ));
            }
        }
        Some(
            div()
                .id("repository-popover")
                .absolute()
                .inset_0()
                .occlude()
                .child(panel),
        )
    }
}
