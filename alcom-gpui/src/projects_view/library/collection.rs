// SPDX-License-Identifier: MPL-2.0

//! Shared project presentation and actions across the three library layouts.

use super::*;
use gpui::{MouseButton, ObjectFit, Rgba, StyledImage, hsla, img, rgb, rgba};
use style::{Tone, mark};

mod gallery;
mod list;
mod split;

pub(super) fn title(p: &TauriProject) -> &str {
    p.display_name().unwrap_or(p.name())
}

fn initials(name: &str) -> String {
    name.split(|c: char| c.is_whitespace() || matches!(c, '/' | '—'))
        .filter_map(|word| word.chars().next())
        .take(2)
        .collect::<String>()
        .to_uppercase()
}

// GPUI clips children to a rectangle. Each painted layer needs the same
// corners as the cover, including the gradient while an image loads.
fn round_artwork<T: Styled>(layer: T, height: f32, panorama: bool, preview: Option<f32>) -> T {
    if let Some(width) = preview {
        layer.rounded(px(width * 0.012))
    } else if panorama {
        layer.rounded(px(15.))
    } else if height <= 60. {
        layer.rounded(px(7.))
    } else {
        layer.rounded_t(px(13.))
    }
}

fn monogram(name: String, hue: f32, height: f32, panorama: bool, preview: Option<f32>) -> Div {
    let layer = || round_artwork(div(), height, panorama, preview);
    let height = preview.map_or(height, |w| (w * 0.055).clamp(15., 27.));
    let size = (height * 0.36).min(38.);
    layer()
        .size_full()
        .relative()
        .overflow_hidden()
        .flex()
        .items_center()
        .justify_center()
        .bg(hsla(hue, 0.46, 0.35, 1.))
        .child(layer().absolute().inset_0().bg(linear_gradient(
            32.,
            linear_color_stop(rgba(0x181c37c9), 0.),
            linear_color_stop(rgba(0x181c3700), 1.),
        )))
        .when(height > 60. || preview.is_some(), |d| {
            d.child(
                svg()
                    .data(include_bytes!("rings.svg"))
                    .absolute()
                    .inset_0()
                    .size_full()
                    .text_color(rgba(0xffffff1c)),
            )
        })
        .text_color(rgb(0xffffff))
        .text_size(px(size))
        .line_height(px(size * 1.2))
        .font_weight(FontWeight::EXTRA_BOLD)
        .child(div().child(name))
}

pub(super) fn favorite_icon(favorite: bool, ink: Rgba, size: f32) -> gpui::Svg {
    if favorite {
        let gold = rgb(0xffda79);
        svg()
            .data(&crate::projects::icons::svg_bytes_filled_with_width(
                Icon::Star,
                gold,
                1.8,
            ))
            .size(px(size))
            .flex_shrink_0()
            .text_color(gold)
    } else {
        mark(Icon::Star, size, ink)
    }
}

fn metadata(icon: Icon, ink: Rgba, label: impl Into<SharedString>) -> Div {
    let label = label.into();
    div()
        .debug_selector(|| format!("metadata-{label}"))
        .flex()
        .min_w_0()
        .items_center()
        .gap(px(6.))
        .text_color(ink)
        .child(mark(icon, 14., ink))
        .child(div().truncate().child(label))
}

fn unavailable(p: &TauriProject, lang: Language) -> Option<&'static str> {
    if !p.is_exists() {
        Some(lang.ui("library.missing_folder"))
    } else if !p.is_valid() {
        Some(lang.ui("library.invalid_project"))
    } else {
        None
    }
}

impl ProjectsView {
    // Sample once for all visible rows. An idle library needs a redraw even
    // when neither the project list nor Unity's status has changed.
    fn refresh_modified_times(&mut self, cx: &mut Context<Self>) {
        #[cfg(test)]
        if let Some(now) = self.library.fixed_now_ms {
            self.library.now_ms = now;
            return;
        }
        self.library.now_ms = cx
            .background_executor()
            .scheduler_executor()
            .scheduler()
            .clock()
            .utc_now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as i64;
        self.library.modified_timer.get_or_insert_with(|| {
            let timer = cx.background_executor().timer(Duration::from_secs(60));
            cx.spawn(async move |view, cx| {
                timer.await;
                let _ = view.update(cx, |view, cx| {
                    view.library.modified_timer = None;
                    if view.library_open() {
                        cx.notify();
                    }
                });
            })
        });
    }

    pub(in crate::projects_view) fn library_body(
        &mut self,
        c: Palette,
        s: Size,
        cx: &mut Context<Self>,
    ) -> Div {
        let order = self.library_order();
        if order.is_empty() {
            let filtered = !self.search_query.is_empty() || self.library.filter != Filter::All;
            let (icon, label, description) = if filtered {
                (
                    Icon::Search,
                    c.language.ui("library.no_matching_projects"),
                    c.language
                        .ui("library.try_different_project_name_path_unity"),
                )
            } else if self.library.favorites {
                (
                    Icon::Star,
                    c.language.ui("library.no_favorites_yet"),
                    c.language.ui("library.star_project_keep_here"),
                )
            } else {
                (
                    Icon::FolderPlus,
                    c.language.ui("library.no_projects_yet"),
                    c.language.ui("library.add_existing_project_create_new_one"),
                )
            };
            return div()
                .size_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(12.))
                .child(mark(icon, 36., c.accent))
                .child(
                    div()
                        .text_size(px(20.))
                        .font_weight(FontWeight::BOLD)
                        .child(label),
                )
                .child(div().text_color(c.sub).child(description))
                .when(filtered || self.library.favorites, |d| {
                    d.child(
                        c.button(
                            "clear-filter",
                            if filtered {
                                c.language.ui("common.clear_filters")
                            } else {
                                c.language.ui("library.all_projects")
                            },
                            None,
                            Tone::Solid,
                            s.control,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if filtered {
                                this.library.filter = Filter::All;
                                this.set_search_query("", cx);
                            } else {
                                this.open_collection(false, cx);
                            }
                        })),
                    )
                });
        }
        self.refresh_modified_times(cx);
        match self.library.prefs.view {
            LibraryView::Gallery => self.gallery(order, c, s, cx),
            LibraryView::List => self.project_list(order, c, s, cx),
            LibraryView::Split => self.split(order, c, s, cx),
        }
    }

    pub(super) fn artwork(&self, p: &TauriProject, height: f32, panorama: bool) -> Div {
        self.project_artwork(p, height, panorama, None)
    }

    pub(super) fn preview_artwork(&self, p: &TauriProject, height: f32, width: f32) -> Div {
        self.project_artwork(p, height, false, Some(width))
    }

    fn project_artwork(
        &self,
        p: &TauriProject,
        height: f32,
        panorama: bool,
        preview: Option<f32>,
    ) -> Div {
        let hue = p
            .path()
            .chars()
            .fold(0_u32, |n, c| (n * 31 + c as u32) % 360) as f32
            / 360.;
        let letters = if panorama {
            String::new()
        } else {
            initials(title(p))
        };
        let fallback =
            move || monogram(letters.clone(), hue, height, panorama, preview).into_any_element();
        let area = div()
            .relative()
            .overflow_hidden()
            .w_full()
            .h(px(height))
            .flex_shrink_0();
        if !self.library.prefs.hide_covers
            && let Some(path) = self.library.prefs.covers.get(p.path())
        {
            // Tie decoded images to the lifetime of the visible artwork.
            // The default app cache would keep every cover ever scrolled past.
            let id = (
                SharedString::from(path.clone()),
                self.library.cover_revision,
            );
            let cover = round_artwork(img(PathBuf::from(path)), height, panorama, preview)
                .absolute()
                .inset_0()
                .w_full()
                .h(px(height))
                .max_w_full()
                .max_h_full()
                .object_fit(ObjectFit::Cover)
                .with_loading(fallback.clone())
                .with_fallback(fallback);
            area.image_cache(gpui::retain_all(id)).child(cover)
        } else {
            area.child(fallback())
        }
    }

    pub(super) fn kind(&self, p: &TauriProject) -> (Icon, SharedString) {
        let kind = listing::project_type_kind(&p.project_type());
        let icon = match kind {
            ProjectTypeKind::Avatars => Icon::UserRound,
            ProjectTypeKind::Worlds => Icon::Globe,
            _ => Icon::Box,
        };
        let label = match kind {
            ProjectTypeKind::Avatars => self.language.ui("common.avatar").into(),
            ProjectTypeKind::Worlds => self.language.ui("common.world").into(),
            _ => self.tr(listing::display_type_key(kind)),
        };
        (icon, label)
    }

    fn kind_badge(&self, p: &TauriProject) -> Div {
        let (icon, kind) = self.kind(p);
        metadata(icon, rgb(0xffffff), kind)
            .bg(rgba(0x12151dcc))
            .rounded(px(7.))
            .px(px(9.))
            .h(px(26.))
            .text_size(px(12.))
            .font_weight(FontWeight::SEMIBOLD)
    }

    fn modified(&self, p: &TauriProject) -> String {
        let (key, count) = listing::format_date_offset(p.last_modified(), self.library.now_ms);
        if self.language == Language::En {
            if key == "general:last modified:minutes" && count > 0 {
                return format!("{count} min ago");
            }
            if key == "general:last modified:days" && count == 1 {
                return "Yesterday".into();
            }
        }
        self.env
            .locales
            .t(self.language, key, &Values::new().count(count))
            .into_owned()
    }

    pub(super) fn focus_project(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        let order = self.library_order();
        let Some(&id) = order.get(index) else {
            return;
        };
        let path = self.library_source()[id].path().to_owned();
        self.library.select(path);
        let s = self.library_metrics(w).1;
        match self.library.prefs.view {
            LibraryView::Split => self.library.reveal_project(index, s),
            LibraryView::Gallery => self.library.scroll.scroll_to_item(
                index / gallery::columns(s.inner),
                gpui::ScrollStrategy::Nearest,
            ),
            LibraryView::List => self
                .library
                .scroll
                .scroll_to_item(index, gpui::ScrollStrategy::Nearest),
        }
        if let Some(focus) = &self.library.list_focus {
            focus.focus(w, cx);
        }
        cx.notify();
    }

    fn project_key(
        &mut self,
        path: &str,
        e: &gpui::KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let stroke = &e.keystroke;
        let key = stroke.key.as_str();
        if (key == "f10" && stroke.modifiers.shift) || key == "contextmenu" {
            self.open_project_menu(path.to_owned(), Some(w.viewport_size().center()), cx);
        } else if matches!(key, "up" | "down" | "left" | "right" | "home" | "end")
            && !stroke.modifiers.modified()
        {
            let order = self.library_order();
            let projects = self.library_source();
            let Some(pos) = order.iter().position(|&id| projects[id].path() == path) else {
                return;
            };
            let columns = if self.library.prefs.view == LibraryView::Gallery {
                gallery::columns(self.library_metrics(w).1.inner)
            } else {
                1
            };
            let next = match key {
                "home" => 0,
                "end" => order.len() - 1,
                "up" => pos.saturating_sub(columns),
                "down" => (pos + columns).min(order.len() - 1),
                "left" => pos.saturating_sub(1),
                "right" => (pos + 1).min(order.len() - 1),
                _ => return,
            };
            self.focus_project(next, w, cx);
        } else {
            return;
        }
        cx.stop_propagation();
    }

    fn project_container(&self, p: &TauriProject, cx: &mut Context<Self>) -> Stateful<Div> {
        let path = p.path().to_string();
        div()
            .id(SharedString::from(format!("project-{path}")))
            .role(gpui::Role::Group)
            .aria_label(title(p).to_owned())
            .aria_description(format!("{} · {}", self.kind(p).1, p.unity()))
            .on_key_down(cx.listener({
                let path = path.clone();
                move |v, e, w, cx| v.project_key(&path, e, w, cx)
            }))
            .debug_selector(|| format!("project-{path}"))
            .flex()
            .min_w_0()
            .flex_shrink_0()
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                    this.open_project_menu(path.clone(), Some(event.position), cx);
                }),
            )
    }

    fn inspect_button(
        &self,
        p: &TauriProject,
        id: &'static str,
        c: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let path = p.path().to_owned();
        div()
            .id(id)
            .control(
                c.language
                    .message("library.inspect", Values::new().var("name", title(p))),
                c,
            )
            .when(id == "cover", |d| d.tab_stop(false))
            .when(
                id != "cover" && self.library.selected.as_deref() == Some(p.path()),
                |d| {
                    d.when_some(self.library.list_focus.as_ref(), |d, f| {
                        d.track_focus(&f.clone().tab_stop(true))
                    })
                },
            )
            .cursor_pointer()
            .min_w_0()
            .on_click(
                cx.listener(move |this, _, window, cx| this.inspect(path.clone(), window, cx)),
            )
    }

    fn more(&self, p: &TauriProject, c: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let path = p.path().to_owned();
        c.button("more", "", None, Tone::Bare, 28.)
            .aria_label(
                c.language
                    .message("library.more_actions", Values::new().var("name", title(p))),
            )
            .child(mark(Icon::Ellipsis, 20., c.sub))
            .on_click(cx.listener(move |this, event, _, cx| {
                this.open_project_menu(path.clone(), ContextMenu::position_from_event(event), cx)
            }))
    }

    fn star(
        &self,
        p: &TauriProject,
        c: Palette,
        overlay: bool,
        size: f32,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let path = p.path().to_owned();
        let ink = if overlay { rgb(0xffffff) } else { c.sub };
        c.button("favorite", "", None, Tone::Bare, size)
            .aria_label(
                c.language
                    .message("library.favorite", Values::new().var("name", title(p))),
            )
            .aria_toggled(p.favorite().into())
            .when(self.loading(), |d| d.unavailable(c.language))
            .when(overlay, |d| d.bg(rgba(0x12151dcc)))
            .child(favorite_icon(p.favorite(), ink, 17.))
            .when(!self.loading(), |d| {
                d.on_click(cx.listener(move |this, _, _, cx| this.toggle_favorite(&path, cx)))
            })
    }

    pub(super) fn launch(
        &self,
        p: &TauriProject,
        c: Palette,
        height: f32,
        primary: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        use unity::OpenUnityButtonAction::*;
        self.unity_targets.borrow_mut().insert(p.path().to_owned());
        let action = unity::open_unity_button_action(self.unity_statuses.get(p.path()));
        let key = match action {
            Open => "projects:button:open unity",
            Opening => "projects:button:opening unity",
            BringToFront => "projects:button:bring unity to front",
            AlreadyOpen => "projects:button:unity is open",
        };
        let disabled = unavailable(p, c.language).is_some()
            || self.loading()
            || self.manage.as_ref().is_some_and(|m| m.is_loading())
            || self.open_unity_guard_active(p.path())
            || matches!(action, Opening | AlreadyOpen);
        let path = p.path().to_owned();
        let version = p.unity().to_owned();
        let revision = p.unity_revision().map(str::to_owned);
        let icon = if matches!(action, Opening) {
            Icon::LoaderCircle
        } else {
            Icon::Play
        };
        c.button(
            "launch",
            self.tr(key),
            Some(icon),
            if primary { Tone::Primary } else { Tone::Active },
            height,
        )
        .aria_description(title(p).to_owned())
        .when(disabled, |b| b.opacity(0.5).unavailable(c.language))
        .when(!disabled, |b| {
            b.on_click(cx.listener(move |this, _, _, cx| {
                if matches!(action, BringToFront) {
                    this.bring_unity_to_front_clicked(path.clone(), cx);
                } else {
                    this.open_unity_clicked(
                        path.clone(),
                        Some(version.clone()),
                        revision.clone(),
                        cx,
                    );
                }
            }))
        })
    }

    fn manage_button(
        &self,
        p: &TauriProject,
        c: Palette,
        height: f32,
        full: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let path = p.path().to_owned();
        let action = PackageAction::for_project(p);
        let migration = action.migration();
        let disabled = unavailable(p, c.language).is_some() || self.loading() || !action.enabled();
        let label = if migration {
            self.tr("projects:button:migrate")
        } else if full {
            c.language.ui("library.manage_packages").into()
        } else {
            c.language.ui("common.manage").into()
        };
        c.button(
            "manage",
            label,
            if migration {
                Some(Icon::ArrowUp)
            } else {
                full.then_some(Icon::Package)
            },
            if migration {
                Tone::Warning
            } else {
                Tone::Solid
            },
            height,
        )
        .aria_description(title(p).to_owned())
        .when(disabled, |b| b.opacity(0.6).unavailable(c.language))
        .when(!disabled, |b| {
            b.when(migration, |b| b.debug_selector(|| "migrate-legacy".into()))
                .on_click(cx.listener(move |this, _, _, cx| this.open_project_packages(&path, cx)))
        })
    }

    fn backup_action(
        &self,
        p: &TauriProject,
        c: Palette,
        height: f32,
        tone: Tone,
        full: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let path = p.path().to_owned();
        let disabled = unavailable(p, c.language).is_some() || self.loading();
        let label = if full {
            self.tr("projects:backup")
        } else {
            "".into()
        };
        c.button("backup", label, Some(Icon::Archive), tone, height)
            .aria_label(self.tr("projects:backup"))
            .aria_description(title(p).to_owned())
            .when(disabled, |b| b.opacity(0.5).unavailable(c.language))
            .when(!disabled, |b| {
                b.on_click(
                    cx.listener(move |this, _, _, cx| this.open_backup_dialog(path.clone(), cx)),
                )
            })
    }
}
