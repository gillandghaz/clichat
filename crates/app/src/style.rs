// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 gillandghaz and Clichat contributors

//! The design tokens: cool grey-green paper, dark ink, ultramarine accent,
//! and a highlighter yellow reserved for "where I am now".

use crate::assets::icon_path;
use gpui_kit::*;

#[derive(Clone, Copy)]
pub struct Palette {
    pub paper: Hsla,
    pub sheet: Hsla,
    pub side: Hsla,
    pub ink: Hsla,
    pub ink2: Hsla,
    pub ink3: Hsla,
    pub line: Hsla,
    pub line2: Hsla,
    pub accent: Hsla,
    pub on_accent: Hsla,
    pub marker: Hsla,
    pub ok: Hsla,
    pub err: Hsla,
    pub warn: Hsla,
    /// Accent-tinted sheet, used for the user's bubbles and selected options.
    pub tint: Hsla,
    /// Translucent ink, used for hover backgrounds.
    pub hover: Hsla,
}

fn hex(v: u32) -> Hsla {
    rgb(v).into()
}

fn hexa(v: u32) -> Hsla {
    rgba(v).into()
}

pub const LIGHT: fn() -> Palette = || Palette {
    paper: hex(0xeef1ef),
    sheet: hex(0xf8faf9),
    side: hex(0xe3e8e5),
    ink: hex(0x1a2421),
    ink2: hex(0x45534e),
    ink3: hex(0x76847f),
    line: hex(0xcbd3cf),
    line2: hex(0xdde3e0),
    accent: hex(0x3446d3),
    on_accent: hex(0xffffff),
    marker: hex(0xf2cf3d),
    ok: hex(0x2e7d4f),
    err: hex(0xb83a2e),
    warn: hex(0x8a5a00),
    tint: hex(0xe6e9f6),
    hover: hexa(0x1a24210f),
};

pub const DARK: fn() -> Palette = || Palette {
    paper: hex(0x151a1d),
    sheet: hex(0x1c2226),
    side: hex(0x101417),
    ink: hex(0xe3e8e6),
    ink2: hex(0xb1bbb7),
    ink3: hex(0x808c88),
    line: hex(0x2e383d),
    line2: hex(0x232a2e),
    accent: hex(0x8f9cff),
    on_accent: hex(0x11152e),
    marker: hex(0xe5c444),
    ok: hex(0x61c58e),
    err: hex(0xf08070),
    warn: hex(0xe6b25a),
    tint: hex(0x2a3047),
    hover: hexa(0xe3e8e60f),
};

pub fn palette(dark: bool) -> Palette {
    if dark { DARK() } else { LIGHT() }
}

pub const SANS: &str = "Atkinson Hyperlegible Next";
pub const MONO: &str = "JetBrains Mono";

/// A 16 px line icon from our set, tinted with `color`.
pub fn icon(name: &str, color: Hsla) -> Svg {
    svg().path(icon_path(name)).size(px(16.)).flex_none().text_color(color)
}
