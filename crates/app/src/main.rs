// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 gillandghaz and Clichat contributors

//! Clichat: a native Rust chat window for the Claude Code CLI.

// No console window in Windows release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

mod app;
mod assets;
mod notify;
mod style;

use clichat_core::platform::APP_NAME;
use clichat_core::settings::{Settings, Theme as ThemeChoice};
use gpui_kit::component::theme::{Theme, ThemeMode, ThemeRegistry};
use gpui_kit::prelude::*;
use gpui_kit::*;
use std::borrow::Cow;

actions!(clichat, [NewChat, ToggleSidebar, FindInChat, StopClaude, PrevMessage, NextMessage, FocusComposer]);

/// Registers our light/dark themes and fonts with GPUI Kit, then applies `dark`.
pub fn apply_theme(dark: bool, window: Option<&mut Window>, cx: &mut App) {
    let (light, dark_theme) = {
        let reg = ThemeRegistry::global(cx);
        (reg.themes().get("Clichat Light").cloned(), reg.themes().get("Clichat Dark").cloned())
    };
    {
        let theme = Theme::global_mut(cx);
        if let Some(l) = light {
            theme.light_theme = l;
        }
        if let Some(d) = dark_theme {
            theme.dark_theme = d;
        }
        theme.font_family = style::SANS.into();
        theme.mono_font_family = style::MONO.into();
        theme.font_size = px(14.);
    }
    Theme::change(if dark { ThemeMode::Dark } else { ThemeMode::Light }, window, cx);
}

fn main() {
    gpui_kit::application().with_assets(assets::Assets).run(|cx| {
        gpui_kit::init(cx);
        notify::register();

        let _ = cx.text_system().add_fonts(vec![
            Cow::Borrowed(assets::FONT_SANS),
            Cow::Borrowed(assets::FONT_MONO),
            Cow::Borrowed(assets::FONT_MONO_BOLD),
        ]);
        if let Err(e) = ThemeRegistry::global_mut(cx).load_themes_from_str(assets::THEME_JSON) {
            eprintln!("theme: {e}");
        }

        // First launch follows the system's light/dark setting; after that the
        // last choice wins.
        let mut settings = Settings::load();
        let dark = match settings.theme.clone() {
            Some(t) => t == ThemeChoice::Dark,
            None => {
                let dark = matches!(cx.window_appearance(), WindowAppearance::Dark | WindowAppearance::VibrantDark);
                settings.theme = Some(if dark { ThemeChoice::Dark } else { ThemeChoice::Light });
                settings.save();
                dark
            }
        };
        apply_theme(dark, None, cx);

        cx.bind_keys([
            KeyBinding::new("ctrl-n", NewChat, None),
            KeyBinding::new("ctrl-b", ToggleSidebar, None),
            KeyBinding::new("ctrl-f", FindInChat, None),
            KeyBinding::new("escape", StopClaude, Some("ChatApp")),
            KeyBinding::new("alt-up", PrevMessage, None),
            KeyBinding::new("alt-down", NextMessage, None),
        ]);

        let options = WindowOptions {
            window_bounds: Some(WindowBounds::centered(None, size(px(1180.), px(800.)), cx)),
            window_min_size: Some(size(px(680.), px(480.))),
            // Our own title bar (themed, with the window buttons on the right) replaces the system one.
            titlebar: Some(TitlebarOptions { title: Some(APP_NAME.into()), ..gpui_kit::component::TitleBar::title_bar_options() }),
            window_background: if cfg!(windows) { WindowBackgroundAppearance::MicaBackdrop } else { WindowBackgroundAppearance::Opaque },
            app_id: Some(clichat_core::platform::APP_ID.into()),
            ..Default::default()
        };
        gpui_kit::open_window(options, cx, move |window, cx| cx.new(|cx| app::ChatApp::new(settings, window, cx))).detach_and_log_err(cx);
    });
}
