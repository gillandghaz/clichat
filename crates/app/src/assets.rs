// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 gillandghaz and Clichat contributors

//! Embedded assets: the app's own icon set first, then GPUI Kit's bundle
//! (which component internals such as checkboxes and scrollbars draw from).

use gpui_kit::{AssetSource, SharedString};
use std::borrow::Cow;

macro_rules! icons {
    ($($name:literal),* $(,)?) => {
        &[$(($name, include_bytes!(concat!("../assets/icons/", $name, ".svg")))),*]
    };
}

/// Our line icons, served at `app/<name>.svg`.
const ICONS: &[(&str, &[u8])] = icons![
    "alert",
    "arrow-down",
    "bell",
    "arrow-up",
    "at",
    "bot",
    "check",
    "chevron",
    "chevron-down",
    "chevron-up",
    "copy",
    "cpu",
    "download",
    "external",
    "file",
    "file-edit",
    "folder",
    "globe",
    "help",
    "history",
    "home",
    "image",
    "list",
    "login",
    "monitor",
    "moon",
    "offline",
    "paperclip",
    "pencil",
    "plan",
    "plus",
    "retry",
    "search",
    "shield",
    "sidebar",
    "slash",
    "sliders",
    "sparkle",
    "star",
    "stop",
    "sun",
    "terminal",
    "trash",
    "up",
    "wrench",
    "x",
    "zap",
];

/// Full-colour app logo (sidebar header).
pub const LOGO_PNG: &[u8] = include_bytes!("../assets/app-icon.png");

pub const FONT_SANS: &[u8] = include_bytes!("../assets/fonts/AtkinsonHyperlegibleNext.ttf");
pub const FONT_MONO: &[u8] = include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf");
pub const FONT_MONO_BOLD: &[u8] = include_bytes!("../assets/fonts/JetBrainsMono-Bold.ttf");
pub const THEME_JSON: &str = include_str!("../assets/theme.json");

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui_kit::Result<Option<Cow<'static, [u8]>>> {
        if path == "app/logo.png" {
            return Ok(Some(Cow::Borrowed(LOGO_PNG)));
        }
        if let Some(name) = path.strip_prefix("app/").and_then(|p| p.strip_suffix(".svg"))
            && let Some((_, bytes)) = ICONS.iter().find(|(n, _)| *n == name)
        {
            return Ok(Some(Cow::Borrowed(bytes)));
        }
        gpui_kit::assets::Assets.load(path)
    }

    fn list(&self, path: &str) -> gpui_kit::Result<Vec<SharedString>> {
        gpui_kit::assets::Assets.list(path)
    }
}

/// Asset path of one of our icons.
pub fn icon_path(name: &str) -> SharedString {
    format!("app/{name}.svg").into()
}
