// SPDX-License-Identifier: MPL-2.0

use super::*;
use gpui::{Anchor, AnchoredPositionMode, anchored, deferred, point};
use style::{Tone, mark};

impl ProjectsView {
    pub(super) fn display_trigger(
        &self,
        c: Palette,
        s: Size,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let open = matches!(self.library.menu, Some(Panel::Display(_)));
        let button = c
            .button(
                "library-display",
                "",
                Some(Icon::SlidersHorizontal),
                if open { Tone::Active } else { Tone::Solid },
                s.control,
            )
            .aria_label(c.language.ui("library.display_options"))
            .aria_expanded(open)
            .when(!open, |d| d.bg(c.field))
            .when(open, |d| d.border_color(c.tint))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.open_menu = None;
                this.library.menu = if open {
                    None
                } else {
                    let focus = cx.focus_handle();
                    focus.focus(window, cx);
                    Some(Panel::Display(focus))
                };
                cx.notify();
            }));
        let trigger = div().flex().flex_col().flex_shrink_0().child(button);
        let Some(Panel::Display(focus)) = &self.library.menu else {
            return trigger;
        };
        let max_height = window.viewport_size().height - px(24.);
        let content = self
            .display_options(c, s, cx)
            .role(gpui::Role::Dialog)
            .aria_label(c.language.ui("library.display_options"))
            .focus_scope(focus)
            .max_h(max_height)
            .overflow_y_scroll()
            .scroll_controls(&self.library.navigation.dialog_scroll)
            .occlude()
            .on_mouse_down_out(cx.listener(|this, _, _, cx| this.close_display(cx)))
            .on_key_down(cx.listener(|this, e: &gpui::KeyDownEvent, _, cx| {
                if e.keystroke.key == "escape" {
                    this.close_display(cx);
                    cx.stop_propagation();
                }
            }));
        trigger.child(deferred(
            anchored()
                .position_mode(AnchoredPositionMode::Local)
                .position(point(px(s.control), px(s.control + 6.)))
                .anchor(Anchor::TopRight)
                .child(content),
        ))
    }

    fn close_display(&mut self, cx: &mut Context<Self>) {
        self.library.menu = None;
        cx.notify();
    }

    fn display_options(&self, c: Palette, s: Size, cx: &mut Context<Self>) -> Stateful<Div> {
        let line = || div().w_full().flex().justify_between().items_center();
        let divider = || div().w_full().h_px().bg(c.border);
        let tabs = || {
            div()
                .flex()
                .w_full()
                .rounded(px(9.))
                .p(px(3.))
                .gap(px(2.))
                .border_1()
                .border_color(c.border)
                .bg(c.field)
        };
        let tab = |label: &'static str, active: bool| {
            c.button(label, label, None, Tone::Bare, 28.)
                .px(px(6.))
                .flex_1()
                .text_size(px(12.5))
                .aria_toggled(active.into())
                .when(active, |d| d.bg(c.hover).text_color(c.text))
        };
        let density = tabs().children(
            [
                (false, c.language.ui("common.comfortable")),
                (true, c.language.ui("common.compact")),
            ]
            .map(|(compact, label)| {
                tab(label, s.compact == compact).on_click(cx.listener(move |this, _, _, cx| {
                    this.theme_state.set_compact(compact);
                    this.write_preferences(cx, move |config| config.gui_compact = compact);
                    cx.notify();
                }))
            }),
        );
        let covers = !self.library.prefs.hide_covers;
        let switch = div()
            .id("project-covers")
            .control(c.language.ui("library.project_covers"), c)
            .role(gpui::Role::Switch)
            .when(covers, |d| d.keyboard_outline(c.on_accent))
            .aria_toggled(covers.into())
            .flex()
            .items_center()
            .rounded_full()
            .w(px(36.))
            .h(px(21.))
            .p(px(3.))
            .cursor_pointer()
            .bg(if covers { c.accent } else { c.hover })
            .when(covers, |d| d.justify_end())
            .child(
                div()
                    .size(px(15.))
                    .rounded_full()
                    .bg(if covers { c.on_accent } else { c.sub }),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.library.prefs.hide_covers = covers;
                this.store_preferences(cx);
                cx.notify();
            }));
        let themes = tabs().children(
            [
                (ThemeMode::System, c.language.ui("common.system")),
                (ThemeMode::Light, c.language.ui("common.light")),
                (ThemeMode::Dark, c.language.ui("common.dark")),
            ]
            .map(|(mode, name)| {
                tab(name, self.theme_mode() == mode)
                    .on_click(cx.listener(move |this, _, _, cx| this.apply_library_theme(mode, cx)))
            }),
        );
        let colors = div().flex().gap(px(4.)).children(
            [
                LibraryAccent::Mint,
                LibraryAccent::Blue,
                LibraryAccent::Lilac,
            ]
            .map(|accent| {
                let palette = Palette::new(self.theme_state.theme().is_dark, accent);
                let active = self.library.prefs.accent == accent;
                div()
                    .id(("accent", accent as usize))
                    .control(
                        c.language.message(
                            "library.accent_label",
                            crate::i18n::Values::new()
                                .var("color", (accent.label(c.language)).to_string()),
                        ),
                        c,
                    )
                    .aria_toggled(active.into())
                    .cursor_pointer()
                    .rounded_full()
                    .size(px(30.))
                    .p(px(2.))
                    .border_1()
                    .border_color(if active { palette.accent } else { c.card })
                    .hover(move |d| d.border_color(palette.accent))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .size_full()
                            .bg(palette.accent)
                            .when(active, |d| {
                                d.child(mark(Icon::Check, 16., palette.on_accent))
                            }),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.library.prefs.accent = accent;
                        this.store_preferences(cx);
                        cx.notify();
                    }))
            }),
        );
        let section = |label: &'static str, buttons: Div| {
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(label)
                .child(buttons)
        };
        div()
            .id("display-options")
            .flex()
            .flex_col()
            .w(px(264.))
            .gap(px(12.))
            .px(px(16.))
            .py(px(11.))
            .bg(c.card)
            .border_1()
            .border_color(c.border)
            .rounded(px(12.))
            .shadow_lg()
            .text_size(px(13.))
            .line_height(px(18.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(c.text)
            .child(
                line()
                    .child(
                        div()
                            .text_size(px(15.))
                            .font_weight(FontWeight::BOLD)
                            .child(c.language.ui("library.display_options")),
                    )
                    .child(
                        c.button("dismiss-display", "", Some(Icon::X), Tone::Bare, 28.)
                            .aria_label(c.language.ui("library.close_display_options"))
                            .mr(px(-5.))
                            .on_click(cx.listener(|this, _, _, cx| this.close_display(cx))),
                    ),
            )
            .child(section(c.language.ui("common.density"), density))
            .child(
                line()
                    .child(c.language.ui("library.project_covers"))
                    .child(switch),
            )
            .child(divider())
            .child(section(c.language.ui("common.theme"), themes))
            .child(
                line()
                    .child(c.language.ui("common.accent_color"))
                    .child(colors),
            )
            .child(divider())
            .child(
                c.button(
                    "reset-display",
                    c.language.ui("common.reset_appearance"),
                    Some(Icon::RefreshCw),
                    Tone::Bare,
                    28.,
                )
                .debug_selector(|| "reset-display".into())
                .px(px(5.))
                .justify_start()
                .text_size(px(12.5))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.theme_state.set_compact(false);
                    this.theme_state.set_mode(ThemeMode::Dark);
                    this.library.prefs.accent = LibraryAccent::Mint;
                    this.library.prefs.hide_covers = false;
                    let prefs = this.library.prefs.clone();
                    this.write_preferences(cx, move |config| {
                        config.gui_compact = false;
                        config.theme = ThemeMode::Dark.as_str().into();
                        config.project_library = Some(prefs);
                    });
                    cx.notify();
                })),
            )
    }
}
