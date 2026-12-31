// SPDX-License-Identifier: MPL-2.0

//! Native Templates and the New project dialog share the versioned snapshot
//! loaded by ALCOM. All modifications go through the existing template store.

mod cards;
mod controls;
mod dialogs;
mod editor;
mod project;
#[cfg(test)]
mod tests;

use super::*;
use crate::packages::{
    TabLoad,
    templates::{
        TemplateCategory as Category,
        catalog::{self, Catalog, Contents, Entry, Kind, file_name},
        editor::{self as data, Candidate, Draft, Export},
        template_display_id, templates_ordered,
    },
};
use alcom_core::state::TemplatesState;
use controls::{Action, Field, Menu, Selection};
use gpui::{MouseButton, rgb, rgba};
use resources::{ResourceDialog, column, line};
use style::{Tone, mark};

#[derive(Default)]
pub(in crate::projects_view) struct Workspace {
    pub(super) favorites: bool,
    pub(in crate::projects_view) scroll: ScrollHandle,
    expanded: Option<String>,
    reveal: Option<gpui::ScrollAnchor>,
    catalog: Option<Arc<Catalog>>,
    // The snapshot also contains translated source names and validation errors.
    loaded: Option<(u32, Language)>,
    catalog_task: Option<gpui::Task<()>>,
    error: Option<String>,
    pub(in crate::projects_view) menu: Option<Menu>,
    modal: Option<Modal>,
    pending_import: Option<Vec<PathBuf>>,
    focus: Option<FocusHandle>,
    pub(super) input: Option<Field>,
    fields: std::cell::RefCell<std::collections::HashMap<Field, FocusHandle>>,
    pending_focus: bool,
    work: Option<gpui::Task<()>>,
    preview: project::Preview,
}

enum Modal {
    Editor(Box<Draft>),
    Import(Vec<Candidate>),
    Export(Export),
    Remove(String),
    Reading,
}

impl Workspace {
    fn input_handle(&self, field: &Field, cx: &mut Context<ProjectsView>) -> FocusHandle {
        self.fields
            .borrow_mut()
            .entry(field.clone())
            .or_insert_with(|| cx.focus_handle().tab_stop(true))
            .clone()
    }

    fn reset_dialog(&mut self) {
        self.modal = None;
        self.pending_import = None;
        self.focus = None;
        self.input = None;
        self.fields.get_mut().clear();
        self.pending_focus = false;
        self.work = None;
        self.menu = None;
        self.preview = Default::default();
    }
    fn draft(&self) -> Option<&Draft> {
        if let Some(Modal::Editor(d)) = &self.modal {
            Some(d)
        } else {
            None
        }
    }
    fn draft_mut(&mut self) -> Option<&mut Draft> {
        if let Some(Modal::Editor(d)) = &mut self.modal {
            Some(d)
        } else {
            None
        }
    }
    fn focus_input(&mut self, field: Field) {
        self.input = Some(field);
        self.pending_focus = true;
    }
    fn expand(&mut self, id: Option<String>) {
        self.expanded = id;
        self.reveal = self
            .expanded
            .as_ref()
            .map(|_| gpui::ScrollAnchor::for_handle(self.scroll.clone()));
    }
}

impl ProjectsView {
    pub(in crate::projects_view) fn template_modal_open(&self) -> bool {
        self.library.templates.modal.is_some()
            || matches!(self.dialog, Some(ProjectDialog::Create(_)))
    }
    fn ensure_catalog(&mut self, store: Arc<TemplatesState>, version: u32, cx: &mut Context<Self>) {
        let ws = &mut self.library.templates;
        if ws.loaded == Some((version, self.language)) {
            return;
        }
        ws.loaded = Some((version, self.language));
        ws.catalog = None;
        ws.error = None;
        self.load_template_catalog(store, version, false, cx);
    }

    // Browsing is local. Opening the package picker also fetches configured
    // sources so it works before the first visit to Manage Packages.
    fn load_template_catalog(
        &mut self,
        store: Arc<TemplatesState>,
        version: u32,
        refresh: bool,
        cx: &mut Context<Self>,
    ) {
        let env = self.env.clone();
        let lang = self.language;
        let task = self.env.tokio.spawn(async move {
            if refresh {
                env.packages
                    .load_fully(&env.settings, &env.io, &env.http, &env.config)
                    .await?;
            }
            Catalog::load(env, store, version, lang).await
        });
        let ws = &mut self.library.templates;
        ws.catalog_task = Some(cx.spawn(async move |view, cx| {
            let result = task.await.map_err(anyhow::Error::from).and_then(|r| r);
            let _ = view.update(cx, |v, cx| {
                let ws = &mut v.library.templates;
                if ws.loaded != Some((version, lang)) {
                    return;
                }
                ws.catalog_task = None;
                match result {
                    Ok(c) => ws.catalog = Some(Arc::new(c)),
                    Err(_) if refresh => v.push_toast(
                        ToastKind::Error,
                        v.language
                            .ui("templates.couldnt_refresh_package_sources_showing_cached"),
                        cx,
                    ),
                    Err(e) => ws.error = Some(e.to_string()),
                }
                if !refresh {
                    v.prepare_project_preview(cx);
                }
                cx.notify();
            });
        }));
    }

    pub(in crate::projects_view) fn templates_body(
        &mut self,
        c: Palette,
        s: Size,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let screen = self.packages.as_ref().unwrap();
        if let Some(info) = screen.creation_load_state().data() {
            self.ensure_catalog(
                screen.templates_state().clone(),
                info.templates_version(),
                cx,
            );
        }
        self.review_pending_templates(cx);
        let screen = self.packages.as_ref().unwrap();
        let ws = &self.library.templates;
        let ready = ws.catalog.is_some() && !screen.template_busy();
        let small = s.inner <= 540.;
        let narrow = s.inner <= 680.;
        let action = |id: &'static str, label: &str, icon, tone| {
            c.button(id, label.to_owned(), Some(icon), tone, s.control)
                .when(narrow, |b| {
                    b.px(px(if s.inner < 322. { 5. } else { 10. }))
                        .text_size(px(12.5))
                })
                .when(!ready, |b| b.opacity(0.55).unavailable(c.language))
        };
        let actions = line()
            .flex_wrap()
            .gap(px(10.))
            .when(small, |d| d.w_full().justify_between())
            .child(
                action(
                    "import-templates",
                    c.language.ui("common.import"),
                    Icon::FileDown,
                    Tone::Solid,
                )
                .when(ready, |b| {
                    b.on_click(cx.listener(|v, _, _, cx| v.pick_template_files(false, cx)))
                }),
            )
            .child(
                action(
                    "create-template",
                    c.language.ui("templates.create_template"),
                    Icon::Plus,
                    Tone::Primary,
                )
                .when(ready, |b| {
                    b.on_click(cx.listener(|v, _, _, cx| v.edit_template(None, false, cx)))
                }),
            );
        let heading = if small {
            column().gap(px(12.))
        } else {
            line().justify_between().gap(px(10.)).flex_wrap()
        };
        let heading = heading
            .flex_shrink_0()
            .mb(px(if s.pad <= 15. {
                16.
            } else if s.compact {
                19.
            } else {
                24.
            }))
            .child(
                div()
                    .font_weight(FontWeight::BOLD)
                    .line_height(px(if s.compact || s.pad <= 15. { 31. } else { 36. }))
                    .text_size(px(if s.pad <= 15. {
                        25.
                    } else if s.compact {
                        26.
                    } else {
                        30.
                    }))
                    .child(c.language.ui("common.templates")),
            )
            .child(actions);
        let page = column()
            .flex_1()
            .min_h_0()
            .text_color(c.text)
            .child(heading)
            .child(self.resource_toolbar([0; 3], c, s, window, cx));
        let err = match screen.creation_load_state() {
            TabLoad::Failed(message) => Some(message),
            _ => ws.error.as_ref(),
        };
        let (Some(catalog), Some(info)) = (&ws.catalog, screen.creation_load_state().data()) else {
            return page.child(
                column()
                    .items_center()
                    .gap(px(12.))
                    .mt(px(55.))
                    .text_color(c.sub)
                    .child(
                        err.cloned()
                            .unwrap_or_else(|| c.language.ui("projects.loading_templates").into()),
                    )
                    .when(err.is_some(), |d| {
                        d.child(
                            c.button(
                                "retry-templates",
                                c.language.ui("common.retry"),
                                Some(Icon::RefreshCw),
                                Tone::Solid,
                                s.control,
                            )
                            .on_click(cx.listener(|v, _, _, cx| {
                                v.packages.as_mut().unwrap().load_creation();
                                cx.notify();
                            })),
                        )
                    }),
            );
        };
        let needle = screen.search().trim().to_lowercase();
        let favorites = info.favorite_templates();
        let rows = templates_ordered(info.templates(), favorites)
            .into_iter()
            .filter_map(|i| catalog.entries.get(&info.templates()[i].id))
            .filter(|t| {
                (!ws.favorites || favorites.contains(&t.info.id)) && t.matches(&needle, c.language)
            })
            .collect::<Vec<_>>();
        let mut scroll = column()
            .id("template-library")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .scroll_controls(&ws.scroll)
            .pb(px(s.pad));
        for (category, label) in [
            (Category::Builtin, c.language.ui("common.built_in")),
            (Category::Alcom, c.language.ui("common.custom")),
            (Category::Vcc, "VCC"),
        ] {
            let entries = rows
                .iter()
                .copied()
                .filter(|e| e.category() == category)
                .collect::<Vec<_>>();
            if entries.is_empty() {
                continue;
            }
            let header = line()
                .gap(px(8.))
                .flex_shrink_0()
                .mt(px(if s.compact {
                    18.
                } else if narrow {
                    19.
                } else {
                    25.
                }))
                .mb(px(if s.compact { 8. } else { 11. }))
                .child(
                    div()
                        .text_size(px(if s.compact { 17. } else { 19. }))
                        .line_height(px(if s.compact { 21. } else { 24. }))
                        .font_weight(FontWeight::BOLD)
                        .child(label),
                )
                .child(count(entries.len(), c));
            scroll = scroll.child(header);
            if category == Category::Builtin {
                let cards = if small { column() } else { line() };
                let cards =
                    cards
                        .gap(px(if small {
                            8.
                        } else if s.inner <= 790. {
                            9.
                        } else {
                            14.
                        }))
                        .flex_shrink_0()
                        .children(entries.iter().map(|e| {
                            self.starter_card(e, favorites.contains(&e.info.id), c, s, cx)
                        }));
                scroll = scroll.child(cards);
                if let Some(entry) = entries
                    .iter()
                    .find(|e| ws.expanded.as_ref() == Some(&e.info.id))
                {
                    scroll = scroll.child(
                        panel(c)
                            .mt(px(10.))
                            .pt(px(4.))
                            .pb(px(7.))
                            .px(px(18.))
                            .bg(c.card.blend(c.accent.opacity(0.05)))
                            .id("built-in-details")
                            .anchor_scroll(ws.reveal.clone())
                            .child(self.template_details(entry, c, s, cx))
                            .child(stripe(c, (true, true))),
                    );
                }
            } else {
                scroll =
                    scroll.child(panel(c).children(entries.iter().enumerate().map(|(i, e)| {
                        self.template_row(
                            e,
                            (i == 0, i + 1 == entries.len()),
                            favorites.contains(&e.info.id),
                            c,
                            s,
                            cx,
                        )
                    })));
            }
        }
        if rows.is_empty() {
            scroll = scroll.child(
                column()
                    .items_center()
                    .justify_center()
                    .h(px(340.))
                    .gap(px(12.))
                    .text_color(c.sub)
                    .child(mark(Icon::FolderSearch, 34., c.sub))
                    .child(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .text_color(c.text)
                            .text_size(px(19.))
                            .child(c.language.ui("templates.no_matching_templates")),
                    )
                    .child(c.language.ui("templates.search_by_name_id_unity_version"))
                    .child(
                        c.button(
                            "clear-template-filters",
                            c.language.ui("common.clear_filters"),
                            Some(Icon::X),
                            Tone::Solid,
                            s.control,
                        )
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.library.templates.favorites = false;
                            v.set_packages_search("", cx);
                        })),
                    ),
            );
        }
        if let Some(anchor) = self.library.templates.reveal.take() {
            anchor.scroll_to(window, cx);
            window.request_animation_frame();
        }
        page.child(scroll)
    }
    fn toggle_template(&mut self, id: &str, cx: &mut Context<Self>) {
        let ws = &mut self.library.templates;
        ws.expand((ws.expanded.as_deref() != Some(id)).then(|| id.to_owned()));
        cx.notify();
    }
}

const PANEL_RADIUS: f32 = 12.;
const INNER_RADIUS: f32 = PANEL_RADIUS - 1.;

fn panel(c: Palette) -> Div {
    column()
        .rounded(px(PANEL_RADIUS))
        .border_1()
        .border_color(c.border)
        .bg(c.card)
        .overflow_hidden()
        .flex_shrink_0()
}

fn stripe(c: Palette, (first, last): (bool, bool)) -> Div {
    // GPUI clips children to rectangular bounds. Give the accent its own
    // rounded edge inside the panel's one-pixel border.
    div()
        .absolute()
        .inset_0()
        .when(first, |d| d.rounded_tl(px(INNER_RADIUS)))
        .when(last, |d| d.rounded_bl(px(INNER_RADIUS)))
        .border_l_3()
        .border_color(c.accent)
}

fn count(n: usize, c: Palette) -> Div {
    div()
        .rounded(px(7.))
        .px(px(7.))
        .py(px(1.))
        .text_size(px(12.))
        .bg(c.soft)
        .text_color(c.sub)
        .child(n.to_string())
}
fn mono(text: String, c: Palette) -> Div {
    div()
        .min_w_0()
        .truncate()
        .font_family(crate::i18n::RichStyle::default().mono_family)
        .text_size(px(12.))
        .text_color(c.sub)
        .child(text)
}
fn date(value: Option<&str>, lang: Language) -> String {
    value
        .and_then(|s| s.parse::<jiff::Timestamp>().ok())
        .map(|t| {
            t.strftime(match lang {
                Language::En => "%b %-d, %Y",
                Language::Ja | Language::ZhHans | Language::ZhHant => "%Y/%m/%d",
                Language::Ko => "%Y. %m. %d.",
                Language::Ru | Language::De => "%d.%m.%Y",
                Language::Fr | Language::Es => "%d/%m/%Y",
            })
            .to_string()
        })
        .unwrap_or_else(|| lang.ui("templates.unknown_date").into())
}
fn note(text: impl Into<SharedString>, c: Palette) -> Div {
    div()
        .text_size(px(12.5))
        .line_height(px(18.))
        .text_color(c.sub)
        .child(text.into())
}
fn title(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(13.5))
        .font_weight(FontWeight::SEMIBOLD)
        .child(text.into())
}
