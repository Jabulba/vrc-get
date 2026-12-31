// SPDX-License-Identifier: MPL-2.0

use super::*;
use gpui::{Rgba, rgb, rgba};

/// Measure a single-line control label in the window's font. GPUI caches
/// shaped runs. Tables share the result across all visible rows.
pub(super) fn label_width(window: &Window, label: impl Into<SharedString>, size: f32) -> f32 {
    let label = label.into();
    let mut style = window.text_style();
    style.font_weight = FontWeight::SEMIBOLD;
    let run = style.to_run(label.len());
    let line = window
        .text_system()
        .shape_line(label, px(size), &[run], None);
    f32::from(line.width).ceil()
}

#[derive(Clone, Copy)]
pub(in crate::projects_view) struct Palette {
    pub language: Language,
    pub motion: bool,
    pub base: Rgba,
    pub nav: Rgba,
    pub card: Rgba,
    pub border: Rgba,
    pub field: Rgba,
    pub soft: Rgba,
    pub hover: Rgba,
    pub text: Rgba,
    pub sub: Rgba,
    pub dim: Rgba,
    pub accent: Rgba,
    pub on_accent: Rgba,
    pub tint: Rgba,
    pub wash: Rgba,
    pub warning: Rgba,
    pub danger: Rgba,
}

#[derive(Clone, Copy)]
pub(in crate::projects_view) struct Size {
    pub mobile: bool,
    pub rail: bool,
    pub sidebar: f32,
    pub pad: f32,
    pub gap: f32,
    pub inner: f32,
    pub control: f32,
    pub compact: bool,
}

impl Size {
    pub fn new(width: f32, compact: bool, collapsed: bool) -> Self {
        let mobile = width <= 785.;
        let rail = collapsed && !mobile;
        let sidebar = if mobile {
            0.
        } else if rail {
            if width <= 1070. { 62. } else { 70. }
        } else if width <= 1070. {
            168.
        } else if width <= 1240. {
            183.
        } else {
            (width * 0.158).clamp(192., 232.)
        };
        let pad = if width <= 500. {
            13.
        } else if compact {
            18.
        } else if width <= 865. {
            15.
        } else if width <= 1070. {
            19.
        } else if width <= 1240. {
            24.
        } else {
            (width * 0.0245).clamp(20., 48.)
        };
        Self {
            mobile,
            rail,
            sidebar,
            pad,
            inner: (width - sidebar - pad * 2.).max(1.),
            gap: if compact {
                12.
            } else if width <= 865. {
                11.
            } else if width <= 1070. {
                13.
            } else if width <= 1240. {
                15.
            } else {
                18.
            },
            control: if compact {
                33.
            } else if width <= 865. {
                35.
            } else {
                38.
            },
            compact,
        }
    }
}

pub(super) trait AccentLabel {
    fn label(self, lang: Language) -> &'static str;
}
impl AccentLabel for LibraryAccent {
    fn label(self, lang: Language) -> &'static str {
        lang.ui(match self {
            Self::Mint => "library.mint",
            Self::Blue => "library.blue",
            Self::Lilac => "library.lilac",
        })
    }
}

impl Palette {
    pub fn new(dark: bool, accent: LibraryAccent) -> Self {
        let color = |d, l| rgb(if dark { d } else { l });
        let (accent, on_accent) = match accent {
            LibraryAccent::Mint => (color(0x66e5c2, 0x087761), color(0x082c25, 0xffffff)),
            LibraryAccent::Blue => (color(0xa1b8ff, 0x3855d9), color(0x101b46, 0xffffff)),
            LibraryAccent::Lilac => (color(0xc7aeff, 0x7344bc), color(0x27114b, 0xffffff)),
        };
        Self {
            language: Language::En,
            motion: true,
            base: color(0x0f1116, 0xf6f8fa),
            nav: color(0x15181f, 0xffffff),
            card: color(0x1b1e26, 0xffffff),
            field: color(0x171a21, 0xffffff),
            border: color(0x2c3039, 0xdfe4ea),
            soft: color(0x232731, 0xf1f4f7),
            hover: color(0x2b303c, 0xe8edf2),
            text: color(0xf4f6fa, 0x202536),
            sub: color(0xa3abbb, 0x576273),
            dim: color(0x8f99a9, 0x697483),
            warning: color(0xffca87, 0xa25403),
            danger: color(0xff9090, 0xb7253f),
            accent,
            on_accent,
            wash: accent.opacity(0.11),
            tint: accent.opacity(0.24),
        }
    }

    pub(super) fn button(
        self,
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        glyph: Option<Icon>,
        tone: Tone,
        height: f32,
    ) -> Stateful<Div> {
        let (background, ink, border, hover) = match tone {
            Tone::Bare => (rgba(0), self.sub, rgba(0), self.hover),
            Tone::Outline => (rgba(0), self.sub, self.accent, self.wash),
            Tone::Solid => (self.soft, self.text, self.border, self.hover),
            Tone::Active => (self.wash, self.accent, rgba(0), self.tint),
            Tone::Primary => (
                self.accent,
                self.on_accent,
                rgba(0),
                self.accent.opacity(0.88),
            ),
            Tone::Warning => (self.soft, self.warning, self.border, self.hover),
            Tone::Danger => (
                self.soft,
                self.danger,
                self.border,
                self.danger.opacity(0.12),
            ),
            Tone::BareDanger => (rgba(0), self.danger, rgba(0), self.danger.opacity(0.12)),
        };
        let label = label.into();
        let empty = label.is_empty();
        div()
            .id(id)
            .control(label.clone(), self)
            // GPUI paints borders over inset shadows. Keep a contrasting
            // inner edge on filled buttons, and recolor the full outline.
            .when(matches!(tone, Tone::Primary), |d| {
                d.focus_visible(move |s| {
                    s.border_color(self.text).shadow(vec![
                        gpui::BoxShadow::new(px(0.), px(0.), self.on_accent.into())
                            .spread_radius(px(3.))
                            .inset(),
                    ])
                })
            })
            .when(matches!(tone, Tone::Outline), |d| {
                d.focus_visible(move |s| s.border_color(self.text).bg(self.tint))
            })
            .flex()
            .items_center()
            .justify_center()
            .gap(px(7.))
            .h(px(height))
            .min_w_0()
            .rounded(px(if height >= 36. { 9. } else { 7. }))
            .border_1()
            .when(matches!(tone, Tone::Outline), |b| b.border_2())
            .border_color(border)
            .bg(background)
            .text_color(ink)
            .text_size(px(13.5))
            .font_weight(FontWeight::SEMIBOLD)
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .when(empty, |b| b.w(px(height)).flex_shrink_0())
            .when(!empty, |b| b.px(px(13.)))
            .when_some(glyph, |b, icon| b.child(mark(icon, 17., ink)))
            .when(!empty, |b| b.child(div().truncate().child(label)))
    }
}

#[derive(Clone, Copy)]
pub(super) enum Tone {
    Bare,
    Outline,
    Solid,
    Active,
    Primary,
    Warning,
    Danger,
    BareDanger,
}

pub(super) struct Hint(pub String, pub Palette);

impl Render for Hint {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let c = self.1;
        div()
            .bg(c.soft)
            .border_1()
            .border_color(c.border)
            .rounded(px(6.))
            .px(px(9.))
            .py(px(5.))
            .text_color(c.text)
            .text_size(px(12.))
            .child(self.0.clone())
    }
}

pub(super) fn mark(glyph: Icon, size: f32, ink: Rgba) -> gpui::Svg {
    svg()
        .data(&crate::projects::icons::svg_bytes_with_width(
            glyph, ink, 1.7,
        ))
        .flex_shrink_0()
        .size(px(size))
        .text_color(ink)
}

pub(super) fn logo() -> gpui::Svg {
    svg().data(br##"<svg viewBox="0 0 34 36" xmlns="http://www.w3.org/2000/svg" fill="#fff">
        <path d="M17 0 33 9 26.5 12.6 17 7.2 7.5 12.6 1 9Z"/>
        <path d="M1 12 7 15.4V24l7.9 4.5V35L1 27.1Z"/>
        <path d="M33 12v15.1L19.1 35v-6.5L27 24v-8.6Z"/>
        <path d="m10.2 14.2 6.8-3.8 6.8 3.8-6.8 3.9zM10 17.4l5.5 3.2v5.2l-5.5-3.2zm14 0-5.5 3.2v5.2l5.5-3.2z"/>
    </svg>"##).w(px(34.)).h(px(36.)).flex_shrink_0()
}

pub(super) fn package_glyph(id: &str, c: Palette, small: bool) -> Div {
    let name = id.to_ascii_lowercase();
    let (icon, color) = if name.contains("modular-avatar") {
        (Icon::Layers, 0x94b7ff)
    } else if name.contains("worlds") {
        (Icon::Globe, 0x46d7c8)
    } else if name.contains("udon") || name.contains("script") {
        (Icon::SquareTerminal, 0xb79af3)
    } else if name.contains("sim") || name.contains("play") {
        (Icon::Play, 0xefbd79)
    } else if name.contains("tool") || name.contains("util") {
        (Icon::Settings2, 0xf58899)
    } else if name.contains("editor") {
        (Icon::PanelsTopLeft, 0x46d7c8)
    } else if name.contains("avatar") {
        (Icon::UserRound, 0xb79af3)
    } else if name == "com.vrchat.base" {
        (Icon::Boxes, 0x94b7ff)
    } else {
        (Icon::Box, 0x94b7ff)
    };
    let color = rgb(color);
    let ink = if c.base.r < 0.5 {
        color
    } else {
        rgb(0x000000).blend(color.opacity(0.58))
    };
    div()
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .rounded(px(10.))
        .size(px(if small { 29. } else { 36. }))
        .bg(ink.opacity(0.12))
        .child(mark(icon, if small { 16. } else { 19. }, ink))
}

pub(super) fn check(c: Palette, yes: bool, partial: bool) -> Div {
    div()
        .flex()
        .items_center()
        .size(px(16.))
        .flex_shrink_0()
        .justify_center()
        .border_1()
        .rounded(px(4.))
        .bg(if yes || partial { c.accent } else { c.soft })
        .border_color(if yes || partial {
            c.accent
        } else {
            c.dim.opacity(0.65)
        })
        .when(yes, |d| d.child(mark(Icon::Check, 13., c.on_accent)))
        .when(partial, |d| {
            d.child(div().w(px(9.)).h(px(2.)).bg(c.on_accent))
        })
}
