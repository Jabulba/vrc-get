/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! The projects-list screen's icons: the lucide set the old UI's projects
//! screen and sidebar render, as gpui svg bytes.
//!
//! gpui paints svgs through resvg as an alpha mask tinted by the element's
//! `text_color`, and resvg honors `stroke` attributes — so lucide's
//! stroke-based path data renders as-is. The shape markup below is taken
//! verbatim from the lucide-react version the old UI pins
//! (`vrc-get-gui/node_modules/lucide-react`), so stroke geometry matches
//! the old UI pixel-for-pixel at the same size.

use gpui::Rgba;

/// The icons the projects screen and app sidebar use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    /// Sidebar: Projects.
    List,
    /// Sidebar: Resources.
    Package,
    /// Sidebar: Settings.
    Settings,
    /// Sidebar: Logs.
    AlignLeft,
    /// Sidebar: version button.
    Info,
    /// Header: refresh.
    RefreshCw,
    /// Header: search field leading icon.
    Search,
    /// Header: list-view toggle.
    LayoutList,
    /// Header: grid-view toggle.
    LayoutGrid,
    /// Table header: descending sort.
    ChevronDown,
    /// Table header: ascending sort.
    ChevronUp,
    /// Table header: unsorted column.
    ChevronsUpDown,
    /// Row/grid: favorite star, filled.
    Star,
    /// Row/grid: favorite star, empty.
    StarOff,
    /// Type icon: avatars.
    CircleUserRound,
    /// Type icon: worlds.
    Globe,
    /// Type icon: unknown.
    CircleHelp,
    /// Unity dialogs: the warning message's icon.
    CircleAlert,
    /// Open-Unity button: opening spinner.
    LoaderCircle,
    /// Row/grid menu trigger.
    Ellipsis,
    /// Grid: sort order ascending.
    ArrowUp,
    /// Grid: sort order descending.
    ArrowDown,
    /// Menu: open directory.
    FolderOpen,
    /// Menu: copy project.
    Copy,
    /// Menu: set display name.
    Pencil,
    /// Menu: remove project.
    Trash2,
    /// Mismatch dialog: checkbox tick.
    Check,
    /// Manage header: back to projects.
    ArrowLeft,
    /// Manage hidden-packages disclosure: collapsed.
    ChevronRight,
    /// Manage row: install.
    CirclePlus,
    /// Manage row: remove.
    CircleMinus,
    /// Manage latest column: upgrade.
    CircleArrowUp,
    /// Wizard step: finished.
    CircleCheck,
    /// Wizard step: active.
    CircleChevronRight,
    /// Wizard step: not started.
    Circle,
    /// Log level: warning.
    OctagonAlert,
    /// Repositories row: remove repository; log level: error.
    CircleX,
    /// Repositories row: drag reorder handle.
    GripVertical,
    /// Log level: debug.
    BugOff,
    /// Log viewer: the auto-scroll toggle.
    ArrowDownFromLine,
    /// Note links: the lucide external-link glyph the old UI's
    /// `ExternalLink` component appended after the URL text.
    ExternalLink,
    Menu,
    PanelsTopLeft,
    PanelLeftOpen,
    PanelLeftClose,
    Boxes,
    LayoutTemplate,
    TriangleAlert,
    Bug,
    RotateCcw,
    Monitor,
    ScrollText,
    BookOpen,
    SquareTerminal,
    ArrowDownToLine,
    Sun,
    Moon,
    FolderPlus,
    FolderSearch,
    Plus,
    SlidersHorizontal,
    Columns2,
    Play,
    Archive,
    Box,
    Clock3,
    Folder,
    CalendarDays,
    Settings2,
    X,
    ArrowDownWideNarrow,
    ArrowUpNarrowWide,
    ListFilter,
    FlaskConical,
    ShieldCheck,
    UserRound,
    BadgeCheck,
    Gem,
    Palette,
    Wrench,
    LockKeyhole,
    FileDown,
    FileUp,
    Link,
    Layers,
    KeyRound,
    Sparkles,
    ArrowRight,
    Unplug,
}

impl Icon {
    #[cfg(test)]
    const ALL: [Icon; 88] = [
        Icon::List,
        Icon::Package,
        Icon::Settings,
        Icon::AlignLeft,
        Icon::Info,
        Icon::RefreshCw,
        Icon::Search,
        Icon::LayoutList,
        Icon::LayoutGrid,
        Icon::ChevronDown,
        Icon::ChevronUp,
        Icon::ChevronsUpDown,
        Icon::Star,
        Icon::StarOff,
        Icon::CircleUserRound,
        Icon::Globe,
        Icon::CircleHelp,
        Icon::LoaderCircle,
        Icon::Ellipsis,
        Icon::ArrowUp,
        Icon::ArrowDown,
        Icon::FolderOpen,
        Icon::Copy,
        Icon::Pencil,
        Icon::Trash2,
        Icon::Check,
        Icon::ArrowLeft,
        Icon::ChevronRight,
        Icon::CirclePlus,
        Icon::CircleMinus,
        Icon::CircleArrowUp,
        Icon::CircleCheck,
        Icon::CircleChevronRight,
        Icon::Circle,
        Icon::OctagonAlert,
        Icon::CircleX,
        Icon::GripVertical,
        Icon::BugOff,
        Icon::ArrowDownFromLine,
        Icon::ExternalLink,
        Icon::Menu,
        Icon::PanelsTopLeft,
        Icon::PanelLeftOpen,
        Icon::PanelLeftClose,
        Icon::Boxes,
        Icon::LayoutTemplate,
        Icon::TriangleAlert,
        Icon::Bug,
        Icon::RotateCcw,
        Icon::Monitor,
        Icon::ScrollText,
        Icon::BookOpen,
        Icon::SquareTerminal,
        Icon::ArrowDownToLine,
        Icon::Sun,
        Icon::Moon,
        Icon::FolderPlus,
        Icon::FolderSearch,
        Icon::Plus,
        Icon::SlidersHorizontal,
        Icon::Columns2,
        Icon::Play,
        Icon::Archive,
        Icon::Box,
        Icon::Clock3,
        Icon::Folder,
        Icon::CalendarDays,
        Icon::Settings2,
        Icon::X,
        Icon::ArrowDownWideNarrow,
        Icon::ArrowUpNarrowWide,
        Icon::ListFilter,
        Icon::FlaskConical,
        Icon::ShieldCheck,
        Icon::UserRound,
        Icon::BadgeCheck,
        Icon::Gem,
        Icon::Palette,
        Icon::Wrench,
        Icon::LockKeyhole,
        Icon::FileDown,
        Icon::FileUp,
        Icon::Link,
        Icon::Layers,
        Icon::KeyRound,
        Icon::Sparkles,
        Icon::ArrowRight,
        Icon::Unplug,
    ];

    /// The inner shape markup in lucide's `0 0 24 24` viewBox, verbatim.
    fn shapes(&self) -> &'static str {
        match self {
            Self::BadgeCheck => {
                r#"<path d="M3.85 8.62a4 4 0 0 1 4.78-4.77 4 4 0 0 1 6.74 0 4 4 0 0 1 4.78 4.78 4 4 0 0 1 0 6.74 4 4 0 0 1-4.77 4.78 4 4 0 0 1-6.75 0 4 4 0 0 1-4.78-4.77 4 4 0 0 1 0-6.76"></path><path d="m16 9-5.5 5.5L8 12"></path>"#
            }
            Self::Gem => {
                r#"<path d="M10.5 3 8 9l4 13 4-13-2.5-6"></path><path d="M17 3a2 2 0 0 1 1.6.8l3 4a2 2 0 0 1 .013 2.382l-7.99 10.986a2 2 0 0 1-3.247 0l-7.99-10.986A2 2 0 0 1 2.4 7.8l2.998-3.997A2 2 0 0 1 7 3z"></path><path d="M2 9h20"></path>"#
            }
            Self::Palette => {
                r#"<path d="M12 22a1 1 0 0 1 0-20 10 9 0 0 1 10 9 5 5 0 0 1-5 5h-2.25a1.75 1.75 0 0 0-1.4 2.8l.3.4a1.75 1.75 0 0 1-1.4 2.8z"></path><circle cx="13.5" cy="6.5" r=".5" fill="currentColor"></circle><circle cx="17.5" cy="10.5" r=".5" fill="currentColor"></circle><circle cx="6.5" cy="12.5" r=".5" fill="currentColor"></circle><circle cx="8.5" cy="7.5" r=".5" fill="currentColor"></circle>"#
            }
            Self::Wrench => {
                r#"<path d="M14.7 6.3a1 1 0 0 0 0 1.4l1.6 1.6a1 1 0 0 0 1.4 0l3.106-3.105c.32-.322.863-.22.983.218a6 6 0 0 1-8.259 7.057l-7.91 7.91a1 1 0 0 1-2.999-3l7.91-7.91a6 6 0 0 1 7.057-8.259c.438.12.54.662.219.984z"></path>"#
            }
            Self::LockKeyhole => {
                r#"<circle cx="12" cy="16" r="1"/><rect x="3" y="10" width="18" height="12" rx="2"/><path d="M7 10V7a5 5 0 0 1 10 0v3"/>"#
            }
            Self::FileDown => {
                r#"<path d="M6 22a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h8a2.4 2.4 0 0 1 1.704.706l3.588 3.588A2.4 2.4 0 0 1 20 8v12a2 2 0 0 1-2 2z"/><path d="M14 2v5a1 1 0 0 0 1 1h5"/><path d="M12 18v-6"/><path d="m9 15 3 3 3-3"/>"#
            }
            Self::FileUp => {
                r#"<path d="M6 22a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h8a2.4 2.4 0 0 1 1.704.706l3.588 3.588A2.4 2.4 0 0 1 20 8v12a2 2 0 0 1-2 2z"/><path d="M14 2v5a1 1 0 0 0 1 1h5"/><path d="M12 12v6"/><path d="m15 15-3-3-3 3"/>"#
            }
            Self::Link => {
                r#"<path d="m11 6 1.5-1.5a5 5 0 0 1 8.415 3.51A5 5 0 0 1 19.5 11.5L18 13"/><path d="m13 18-1.5 1.5a5 5 0 0 1-8.415-3.51A5 5 0 0 1 4.5 12.5L6 11"/><path d="m9 15 6-6"/>"#
            }
            Self::Layers => {
                r#"<path d="M12.83 2.18a2 2 0 0 0-1.66 0L2.6 6.08a1 1 0 0 0 0 1.83l8.58 3.91a2 2 0 0 0 1.66 0l8.58-3.9a1 1 0 0 0 0-1.83z"></path><path d="M2 12a1 1 0 0 0 .58.91l8.6 3.91a2 2 0 0 0 1.65 0l8.58-3.9A1 1 0 0 0 22 12"></path><path d="M2 17a1 1 0 0 0 .58.91l8.6 3.91a2 2 0 0 0 1.65 0l8.58-3.9A1 1 0 0 0 22 17"></path>"#
            }
            Self::KeyRound => {
                r#"<path d="M2.586 17.414A2 2 0 0 0 2 18.828V21a1 1 0 0 0 1 1h3a1 1 0 0 0 1-1v-1a1 1 0 0 1 1-1h1a1 1 0 0 0 1-1v-1a1 1 0 0 1 1-1h.172a2 2 0 0 0 1.414-.586l.814-.814a6.5 6.5 0 1 0-4-4z"></path><circle cx="16.5" cy="7.5" r=".5" fill="currentColor"></circle>"#
            }
            Self::Sparkles => {
                r#"<path d="M11.017 2.814a1 1 0 0 1 1.966 0l1.051 5.558a2 2 0 0 0 1.594 1.594l5.558 1.051a1 1 0 0 1 0 1.966l-5.558 1.051a2 2 0 0 0-1.594 1.594l-1.051 5.558a1 1 0 0 1-1.966 0l-1.051-5.558a2 2 0 0 0-1.594-1.594l-5.558-1.051a1 1 0 0 1 0-1.966l5.558-1.051a2 2 0 0 0 1.594-1.594z"/><path d="M20 2v4"/><path d="M22 4h-4"/><circle cx="4" cy="20" r="2"/>"#
            }
            Self::ArrowRight => r#"<path d="M5 12h14"/><path d="m12 5 7 7-7 7"/>"#,
            Self::FolderSearch => {
                r#"<path d="M10.7 20H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h3.9a2 2 0 0 1 1.69.9l.81 1.2a2 2 0 0 0 1.67.9H20a2 2 0 0 1 2 2v4.1"/><path d="m21 21-1.9-1.9"/><circle cx="17" cy="17" r="3"/>"#
            }
            Self::Unplug => {
                r#"<path d="m19 5 3-3"/><path d="m2 22 3-3"/><path d="M6.3 20.3a2.4 2.4 0 0 0 3.4 0L12 18l-6-6-2.3 2.3a2.4 2.4 0 0 0 0 3.4Z"/><path d="M7.5 13.5 10 11"/><path d="M10.5 16.5 13 14"/><path d="m12 6 6 6 2.3-2.3a2.4 2.4 0 0 0 0-3.4l-2.6-2.6a2.4 2.4 0 0 0-3.4 0Z"/>"#
            }
            Self::List => {
                "<path d=\"M3 5h.01\"/><path d=\"M3 12h.01\"/><path d=\"M3 19h.01\"/><path d=\"M8 5h13\"/><path d=\"M8 12h13\"/><path d=\"M8 19h13\"/>"
            }
            Self::Package => {
                "<path d=\"M11 21.73a2 2 0 0 0 2 0l7-4A2 2 0 0 0 21 16V8a2 2 0 0 0-1-1.73l-7-4a2 2 0 0 0-2 0l-7 4A2 2 0 0 0 3 8v8a2 2 0 0 0 1 1.73z\"/><path d=\"M12 22V12\"/><polyline points=\"3.29 7 12 12 20.71 7\"/><path d=\"m7.5 4.27 9 5.15\"/>"
            }
            Self::Settings => {
                "<path d=\"M9.671 4.136a2.34 2.34 0 0 1 4.659 0 2.34 2.34 0 0 0 3.319 1.915 2.34 2.34 0 0 1 2.33 4.033 2.34 2.34 0 0 0 0 3.831 2.34 2.34 0 0 1-2.33 4.033 2.34 2.34 0 0 0-3.319 1.915 2.34 2.34 0 0 1-4.659 0 2.34 2.34 0 0 0-3.32-1.915 2.34 2.34 0 0 1-2.33-4.033 2.34 2.34 0 0 0 0-3.831A2.34 2.34 0 0 1 6.35 6.051a2.34 2.34 0 0 0 3.319-1.915\"/><circle cx=\"12\" cy=\"12\" r=\"3\"/>"
            }
            Self::AlignLeft => "<path d=\"M21 5H3\"/><path d=\"M15 12H3\"/><path d=\"M17 19H3\"/>",
            Self::Info => {
                "<circle cx=\"12\" cy=\"12\" r=\"10\"/><path d=\"M12 16v-4\"/><path d=\"M12 8h.01\"/>"
            }
            Self::RefreshCw => {
                "<path d=\"M3 12a9 9 0 0 1 9-9 9.75 9.75 0 0 1 6.74 2.74L21 8\"/><path d=\"M21 3v5h-5\"/><path d=\"M21 12a9 9 0 0 1-9 9 9.75 9.75 0 0 1-6.74-2.74L3 16\"/><path d=\"M8 16H3v5\"/>"
            }
            Self::Search => "<path d=\"m21 21-4.34-4.34\"/><circle cx=\"11\" cy=\"11\" r=\"8\"/>",
            Self::LayoutList => {
                "<rect width=\"7\" height=\"7\" x=\"3\" y=\"3\" rx=\"1\"/><rect width=\"7\" height=\"7\" x=\"3\" y=\"14\" rx=\"1\"/><path d=\"M14 4h7\"/><path d=\"M14 9h7\"/><path d=\"M14 15h7\"/><path d=\"M14 20h7\"/>"
            }
            Self::LayoutGrid => {
                "<rect width=\"7\" height=\"7\" x=\"3\" y=\"3\" rx=\"1\"/><rect width=\"7\" height=\"7\" x=\"14\" y=\"3\" rx=\"1\"/><rect width=\"7\" height=\"7\" x=\"14\" y=\"14\" rx=\"1\"/><rect width=\"7\" height=\"7\" x=\"3\" y=\"14\" rx=\"1\"/>"
            }
            Self::ChevronDown => "<path d=\"m6 9 6 6 6-6\"/>",
            Self::ChevronUp => "<path d=\"m18 15-6-6-6 6\"/>",
            Self::ChevronsUpDown => "<path d=\"m7 15 5 5 5-5\"/><path d=\"m7 9 5-5 5 5\"/>",
            Self::Star => {
                "<path d=\"M11.525 2.295a.53.53 0 0 1 .95 0l2.31 4.679a2.12 2.12 0 0 0 1.595 1.16l5.166.756a.53.53 0 0 1 .294.904l-3.736 3.638a2.12 2.12 0 0 0-.611 1.878l.882 5.14a.53.53 0 0 1-.771.56l-4.618-2.428a2.12 2.12 0 0 0-1.973 0L6.396 21.01a.53.53 0 0 1-.77-.56l.881-5.139a2.12 2.12 0 0 0-.611-1.879L2.16 9.795a.53.53 0 0 1 .294-.906l5.165-.755a2.12 2.12 0 0 0 1.597-1.16z\"/>"
            }
            Self::StarOff => {
                "<path d=\"m10.344 4.688 1.181-2.393a.53.53 0 0 1 .95 0l2.31 4.679a2.12 2.12 0 0 0 1.595 1.16l5.166.756a.53.53 0 0 1 .294.904l-3.237 3.152\"/><path d=\"m17.945 17.945.43 2.505a.53.53 0 0 1-.771.56l-4.618-2.428a2.12 2.12 0 0 0-1.973 0L6.396 21.01a.53.53 0 0 1-.77-.56l.881-5.139a2.12 2.12 0 0 0-.611-1.879L2.16 9.795a.53.53 0 0 1 .294-.906l5.165-.755a8 8 0 0 0 .4-.099\"/><path d=\"m2 2 20 20\"/>"
            }
            Self::CircleUserRound => {
                "<path d=\"M17.925 20.056a6 6 0 0 0-11.851.001\"/><circle cx=\"12\" cy=\"11\" r=\"4\"/><circle cx=\"12\" cy=\"12\" r=\"10\"/>"
            }
            Self::Globe => {
                "<circle cx=\"12\" cy=\"12\" r=\"10\"/><path d=\"M12 2a14.5 14.5 0 0 0 0 20 14.5 14.5 0 0 0 0-20\"/><path d=\"M2 12h20\"/>"
            }
            Self::CircleHelp => {
                "<circle cx=\"12\" cy=\"12\" r=\"10\"/><path d=\"M9 9.5a3 2.5 0 0 1 6 0c0 2-2 2-3 3.5\"/><path d=\"M12 17h.01\"/>"
            }
            Self::CircleAlert => {
                "<circle cx=\"12\" cy=\"12\" r=\"10\"/><path d=\"M12 8v4\"/><path d=\"M12 16h.01\"/>"
            }
            Self::LoaderCircle => "<path d=\"M21 12a9 9 0 1 1-6.219-8.56\"/>",
            Self::Ellipsis => {
                "<circle cx=\"12\" cy=\"12\" r=\"1\"/><circle cx=\"19\" cy=\"12\" r=\"1\"/><circle cx=\"5\" cy=\"12\" r=\"1\"/>"
            }
            Self::ArrowUp => "<path d=\"m5 12 7-7 7 7\"/><path d=\"M12 19V5\"/>",
            Self::ArrowDown => "<path d=\"M12 5v14\"/><path d=\"m19 12-7 7-7-7\"/>",
            Self::FolderOpen => {
                "<path d=\"m6 14 1.5-2.9A2 2 0 0 1 9.24 10H20a2 2 0 0 1 1.94 2.5l-1.54 6a2 2 0 0 1-1.95 1.5H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h3.9a2 2 0 0 1 1.69.9l.81 1.2a2 2 0 0 0 1.67.9H18a2 2 0 0 1 2 2v2\"/>"
            }
            Self::Copy => {
                "<rect width=\"14\" height=\"14\" x=\"8\" y=\"8\" rx=\"2\" ry=\"2\"/><path d=\"M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2\"/>"
            }
            Self::Pencil => {
                "<path d=\"M21.174 6.812a1 1 0 0 0-3.986-3.987L3.842 16.174a2 2 0 0 0-.5.83l-1.321 4.352a.5.5 0 0 0 .623.622l4.353-1.32a2 2 0 0 0 .83-.497z\"/><path d=\"m15 5 4 4\"/>"
            }
            Self::Trash2 => {
                "<path d=\"M10 11v6\"/><path d=\"M14 11v6\"/><path d=\"M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6\"/><path d=\"M3 6h18\"/><path d=\"M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2\"/>"
            }
            Self::Check => "<path d=\"M20 6 9 17l-5-5\"/>",
            Self::ArrowLeft => "<path d=\"m12 19-7-7 7-7\"/><path d=\"M19 12H5\"/>",
            Self::ChevronRight => "<path d=\"m9 18 6-6-6-6\"/>",
            Self::CirclePlus => {
                "<circle cx=\"12\" cy=\"12\" r=\"10\"/><path d=\"M8 12h8\"/><path d=\"M12 8v8\"/>"
            }
            Self::CircleMinus => "<circle cx=\"12\" cy=\"12\" r=\"10\"/><path d=\"M8 12h8\"/>",
            Self::CircleArrowUp => {
                "<circle cx=\"12\" cy=\"12\" r=\"10\"/><path d=\"m16 12-4-4-4 4\"/><path d=\"M12 16V8\"/>"
            }
            Self::CircleCheck => {
                "<circle cx=\"12\" cy=\"12\" r=\"10\"/><path d=\"m16 9-5.5 5.5L8 12\"/>"
            }
            Self::CircleChevronRight => {
                "<circle cx=\"12\" cy=\"12\" r=\"10\"/><path d=\"m10 8 4 4-4 4\"/>"
            }
            Self::Circle => "<circle cx=\"12\" cy=\"12\" r=\"10\"/>",
            Self::OctagonAlert => {
                "<path d=\"M12 16h.01\"/><path d=\"M12 8v4\"/><path d=\"M15.312 2a2 2 0 0 1 1.414.586l4.688 4.688A2 2 0 0 1 22 8.688v6.624a2 2 0 0 1-.586 1.414l-4.688 4.688a2 2 0 0 1-1.414.586H8.688a2 2 0 0 1-1.414-.586l-4.688-4.688A2 2 0 0 1 2 15.312V8.688a2 2 0 0 1 .586-1.414l4.688-4.688A2 2 0 0 1 8.688 2z\"/>"
            }
            Self::CircleX => {
                "<circle cx=\"12\" cy=\"12\" r=\"10\"/><path d=\"m15 9-6 6\"/><path d=\"m9 9 6 6\"/>"
            }
            Self::BugOff => {
                "<path d=\"M12 20v-8\"/><path d=\"M12.656 7H14a4 4 0 0 1 4 4v1.344\"/><path d=\"M14.12 3.88 16 2\"/><path d=\"M17.123 17.123A6 6 0 0 1 6 14v-3a4 4 0 0 1 1.72-3.287\"/><path d=\"m2 2 20 20\"/><path d=\"M21 5a4 4 0 0 1-3.55 3.97\"/><path d=\"M22 13h-3.344\"/><path d=\"M3 21a4 4 0 0 1 3.81-4\"/><path d=\"M3 5a4 4 0 0 0 3.55 3.97\"/><path d=\"M6 13H2\"/><path d=\"m8 2 1.88 1.88\"/><path d=\"M9.712 4.06A3 3 0 0 1 15 6v1.13\"/>"
            }
            Self::ArrowDownFromLine => {
                "<path d=\"M19 3H5\"/><path d=\"M12 21V7\"/><path d=\"m6 15 6 6 6-6\"/>"
            }
            Self::GripVertical => {
                "<circle cx=\"9\" cy=\"12\" r=\"1\"/><circle cx=\"9\" cy=\"5\" r=\"1\"/><circle cx=\"9\" cy=\"19\" r=\"1\"/><circle cx=\"15\" cy=\"12\" r=\"1\"/><circle cx=\"15\" cy=\"5\" r=\"1\"/><circle cx=\"15\" cy=\"19\" r=\"1\"/>"
            }
            Self::Menu => r#"<path d="M4 5h16M4 12h16M4 19h16"/>"#,
            Self::PanelsTopLeft => {
                r#"<rect width="18" height="18" x="3" y="3" rx="2"/><path d="M3 9h18"/><path d="M9 21V9"/>"#
            }
            Self::PanelLeftOpen => {
                r#"<rect width="18" height="18" x="3" y="3" rx="2"/><path d="M9 3v18"/><path d="m14 9 3 3-3 3"/>"#
            }
            Self::PanelLeftClose => {
                r#"<rect width="18" height="18" x="3" y="3" rx="2"/><path d="M9 3v18"/><path d="m16 15-3-3 3-3"/>"#
            }
            Self::Boxes => {
                r#"<path d="M2.97 12.92A2 2 0 0 0 2 14.63v3.24a2 2 0 0 0 .97 1.71l3 1.8a2 2 0 0 0 2.06 0L12 19v-5.5l-5-3z"/><path d="m7 16.5-4.74-2.85"/><path d="m7 16.5 5-3"/><path d="M7 16.5v5.17"/><path d="M12 13.5V19l3.97 2.38a2 2 0 0 0 2.06 0l3-1.8a2 2 0 0 0 .97-1.71v-3.24a2 2 0 0 0-.97-1.71L17 10.5z"/><path d="m17 16.5-5-3"/><path d="m17 16.5 4.74-2.85"/><path d="M17 16.5v5.17"/><path d="M7.97 4.42A2 2 0 0 0 7 6.13v4.37l5 3 5-3V6.13a2 2 0 0 0-.97-1.71l-3-1.8a2 2 0 0 0-2.06 0z"/><path d="M12 8 7.26 5.15"/><path d="m12 8 4.74-2.85"/><path d="M12 13.5V8"/>"#
            }
            Self::LayoutTemplate => {
                r#"<rect width="18" height="7" x="3" y="3" rx="1"/><rect width="9" height="7" x="3" y="14" rx="1"/><rect width="5" height="7" x="16" y="14" rx="1"/>"#
            }
            Self::TriangleAlert => {
                r#"<path d="m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3"/><path d="M12 9v4"/><path d="M12 17h.01"/>"#
            }
            Self::Bug => {
                r#"<path d="M12 20v-9"></path><path d="M14 7a4 4 0 0 1 4 4v3a6 6 0 0 1-12 0v-3a4 4 0 0 1 4-4z"></path><path d="M14.12 3.88 16 2"></path><path d="M21 21a4 4 0 0 0-3.81-4"></path><path d="M21 5a4 4 0 0 1-3.55 3.97"></path><path d="M22 13h-4"></path><path d="M3 21a4 4 0 0 1 3.81-4"></path><path d="M3 5a4 4 0 0 0 3.55 3.97"></path><path d="M6 13H2"></path><path d="m8 2 1.88 1.88"></path><path d="M9 7.13V6a3 3 0 1 1 6 0v1.13"></path>"#
            }
            Self::RotateCcw => {
                r#"<path d="M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8"/><path d="M3 3v5h5"/>"#
            }
            Self::Monitor => {
                r#"<rect width="20" height="14" x="2" y="3" rx="2"></rect><line x1="8" x2="16" y1="21" y2="21"></line><line x1="12" x2="12" y1="17" y2="21"></line>"#
            }
            Self::ScrollText => {
                r#"<path d="M15 12h-5"/><path d="M15 8h-5"/><path d="M19 17V5a2 2 0 0 0-2-2H4"/><path d="M8 21h12a2 2 0 0 0 2-2v-1a1 1 0 0 0-1-1H11a1 1 0 0 0-1 1v1a2 2 0 1 1-4 0V5a2 2 0 1 0-4 0v2a1 1 0 0 0 1 1h3"/>"#
            }
            Self::BookOpen => {
                r#"<path d="M12 5v16"/><path d="M20.001 19A2 2 0 0 0 22 17V5a2 2 0 0 0-1.999-2L16 3.002A5 5 0 0 0 12 5a5 5 0 0 0-4-2H4a2 2 0 0 0-2 2v12a2 2 0 0 0 1.999 2H8a5 5 0 0 1 4 2 5 5 0 0 1 4-2z"/>"#
            }
            Self::SquareTerminal => {
                r#"<path d="m7 11 2-2-2-2"/><path d="M11 13h4"/><rect width="18" height="18" x="3" y="3" rx="2" ry="2"/>"#
            }
            Self::ArrowDownToLine => {
                r#"<path d="M12 17V3"/><path d="m6 11 6 6 6-6"/><path d="M19 21H5"/>"#
            }
            Self::Sun => {
                r#"<circle cx="12" cy="12" r="4"/><path d="M12 2v2"/><path d="M12 20v2"/><path d="m4.93 4.93 1.41 1.41"/><path d="m17.66 17.66 1.41 1.41"/><path d="M2 12h2"/><path d="M20 12h2"/><path d="m6.34 17.66-1.41 1.41"/><path d="m19.07 4.93-1.41 1.41"/>"#
            }
            Self::Moon => {
                r#"<path d="M20.985 12.486a9 9 0 1 1-9.473-9.472c.405-.022.617.46.402.803a6 6 0 0 0 8.268 8.268c.344-.215.825-.004.803.401"/>"#
            }
            Self::FolderPlus => {
                r#"<path d="M12 10v6"/><path d="M9 13h6"/><path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"/>"#
            }
            Self::Plus => r#"<path d="M5 12h14"/><path d="M12 5v14"/>"#,
            Self::SlidersHorizontal => {
                r#"<path d="M10 5H3"/><path d="M12 19H3"/><path d="M14 3v4"/><path d="M16 17v4"/><path d="M21 12h-9"/><path d="M21 19h-5"/><path d="M21 5h-7"/><path d="M8 10v4"/><path d="M8 12H3"/>"#
            }
            Self::Columns2 => {
                r#"<rect width="18" height="18" x="3" y="3" rx="2"/><path d="M12 3v18"/>"#
            }
            Self::Play => {
                r#"<path d="M5 5a2 2 0 0 1 3.008-1.728l11.997 6.998a2 2 0 0 1 .003 3.458l-12 7A2 2 0 0 1 5 19z"/>"#
            }
            Self::Archive => {
                r#"<rect width="20" height="5" x="2" y="3" rx="1"/><path d="M4 8v11a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8"/><path d="M10 12h4"/>"#
            }
            Self::Box => {
                r#"<path d="M21 8a2 2 0 0 0-1-1.73l-7-4a2 2 0 0 0-2 0l-7 4A2 2 0 0 0 3 8v8a2 2 0 0 0 1 1.73l7 4a2 2 0 0 0 2 0l7-4A2 2 0 0 0 21 16Z"/><path d="m3.3 7 8.7 5 8.7-5"/><path d="M12 22V12"/>"#
            }
            Self::Clock3 => r#"<circle cx="12" cy="12" r="10"/><path d="M12 6v6h4"/>"#,
            Self::Folder => {
                r#"<path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"/>"#
            }
            Self::CalendarDays => {
                r#"<path d="M8 2v3"/><path d="M16 2v3"/><rect x="3" y="3" width="18" height="18" rx="2"/><path d="M3 9h18"/><path d="M8 13h.01"/><path d="M12 13h.01"/><path d="M16 13h.01"/><path d="M8 17h.01"/><path d="M12 17h.01"/><path d="M16 17h.01"/>"#
            }
            Self::Settings2 => {
                r#"<path d="M14 17H5"/><path d="M19 7h-9"/><circle cx="17" cy="17" r="3"/><circle cx="7" cy="7" r="3"/>"#
            }
            Self::X => r#"<path d="M18 6 6 18"/><path d="m6 6 12 12"/>"#,
            Self::ArrowDownWideNarrow => {
                r#"<path d="m3 16 4 4 4-4"/><path d="M7 20V4"/><path d="M11 4h10"/><path d="M11 8h7"/><path d="M11 12h4"/>"#
            }
            Self::FlaskConical => {
                r#"<path d="M9 2h6M10 2v6L3.5 19a2 2 0 0 0 1.7 3h13.6a2 2 0 0 0 1.7-3L14 8V2M7 14h10"/>"#
            }
            Self::ShieldCheck => {
                r#"<path d="M12 22c5-2 8-5 8-10V5l-8-3-8 3v7c0 5 3 8 8 10Z"/><path d="m9 12 2 2 4-4"/>"#
            }
            Self::ListFilter => r#"<path d="M3 5h18M6 12h12M9 19h6"/>"#,
            Self::ArrowUpNarrowWide => {
                r#"<path d="m3 8 4-4 4 4"/><path d="M7 4v16"/><path d="M11 12h4"/><path d="M11 16h7"/><path d="M11 20h10"/>"#
            }
            Self::UserRound => r#"<circle cx="12" cy="8" r="5"/><path d="M20 21a8 8 0 0 0-16 0"/>"#,
            Self::ExternalLink => {
                "<path d=\"M15 3h6v6\"/><path d=\"M10 14 21 3\"/><path d=\"M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6\"/>"
            }
        }
    }
}

/// Formats an opaque color as `#rrggbb` for svg attributes.
fn svg_color(color: Rgba) -> String {
    format!(
        "#{:02x}{:02x}{:02x}",
        (color.r * 255.0).round() as u8,
        (color.g * 255.0).round() as u8,
        (color.b * 255.0).round() as u8
    )
}

/// Renders `icon` as svg bytes: lucide's stroke geometry, stroked in
/// `color` at lucide's default width. gpui tints the rendered alpha mask
/// with the element's `text_color`; pass the same color there.
pub fn svg_bytes(icon: Icon, color: Rgba) -> Vec<u8> {
    svg_bytes_with_width(icon, color, 2.0)
}

/// As [`svg_bytes`] with an explicit stroke width — the old UI's favorite
/// star renders 1.5 when favorited and 3 when not.
pub fn svg_bytes_with_width(icon: Icon, color: Rgba, stroke_width: f64) -> Vec<u8> {
    format!(
        "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='{stroke}' stroke-width='{stroke_width}' stroke-linecap='round' stroke-linejoin='round'>{shapes}</svg>",
        stroke = svg_color(color),
        stroke_width = stroke_width,
        shapes = icon.shapes(),
    )
    .into_bytes()
}

/// As [`svg_bytes`] with the icon's shapes *filled* in `color` — the old
/// UI's favorite star renders `fill="currentColor"` while favorited (lucide
/// `Star` with `fill` and `strokeWidth 1.5`). gpui tints the rendered alpha
/// mask with the element's `text_color`; pass the same color there.
pub fn svg_bytes_filled_with_width(icon: Icon, color: Rgba, stroke_width: f64) -> Vec<u8> {
    let fill = svg_color(color);
    format!(
        "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='{fill}' stroke='{fill}' stroke-width='{stroke_width}' stroke-linecap='round' stroke-linejoin='round'>{shapes}</svg>",
        fill = fill,
        stroke_width = stroke_width,
        shapes = icon.shapes(),
    )
    .into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::Rgba;

    fn white() -> Rgba {
        Rgba {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 1.0,
        }
    }

    #[test]
    fn every_icon_renders_a_stroked_lucide_svg() {
        for icon in Icon::ALL {
            let svg = String::from_utf8(svg_bytes(icon, white())).expect("svg must be utf-8");
            assert!(
                svg.starts_with("<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24'"),
                "{}: unexpected svg opening: {svg}",
                icondbg(icon)
            );
            assert!(
                svg.contains("fill='none'"),
                "{}: lucide icons are stroke-only",
                icondbg(icon)
            );
            assert!(
                svg.contains("stroke='#ffffff'"),
                "{}: stroke color missing",
                icondbg(icon)
            );
            assert!(
                svg.contains("stroke-width='2'"),
                "{}: default stroke width missing",
                icondbg(icon)
            );
            // Every icon carries at least one drawable shape.
            assert!(
                svg.contains("<path")
                    || svg.contains("<circle")
                    || svg.contains("<rect")
                    || svg.contains("<polyline"),
                "{}: no shapes",
                icondbg(icon)
            );
            assert!(
                svg.ends_with("</svg>"),
                "{}: unterminated svg",
                icondbg(icon)
            );
        }
    }

    #[test]
    fn stroke_width_override_lands_in_the_svg() {
        let svg = String::from_utf8(svg_bytes_with_width(Icon::Star, white(), 1.5)).unwrap();
        assert!(svg.contains("stroke-width='1.5'"));
    }

    #[test]
    fn filled_icons_fill_the_shape_in_the_icon_color() {
        let svg = String::from_utf8(svg_bytes_filled_with_width(Icon::Star, white(), 1.5)).unwrap();
        assert!(svg.contains("fill='#ffffff'"), "fill missing: {svg}");
        assert!(svg.contains("stroke='#ffffff'"), "stroke missing: {svg}");
        assert!(svg.contains("stroke-width='1.5'"));
    }

    fn icondbg(icon: Icon) -> String {
        format!("{icon:?}")
    }
}
