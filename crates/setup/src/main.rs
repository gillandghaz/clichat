// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 gillandghaz and Clichat contributors

//! Clichat Setup: one program that installs Clichat and, run with
//! `--uninstall` (or as `uninstall.exe`), removes it again.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

// The app's design tokens and embedded assets, shared so setup looks the same.
#[path = "../../app/src/assets.rs"]
#[allow(dead_code)]
mod assets;
mod install;
#[path = "../../app/src/style.rs"]
#[allow(dead_code)]
mod style;
mod wizard;

use clichat_core::settings::{Settings, Theme as ThemeChoice};
use gpui_kit::component::theme::{Theme, ThemeMode, ThemeRegistry};
use gpui_kit::*;
use std::borrow::Cow;
use wizard::{Mode, Wizard};

fn mode_from_args() -> Mode {
    let by_flag = std::env::args().any(|a| a == "--uninstall");
    let by_name = std::env::current_exe()
        .ok()
        .and_then(|p| p.file_stem().map(|s| s.to_string_lossy().to_lowercase()))
        .is_some_and(|s| s.contains("uninstall"));
    #[cfg(debug_assertions)]
    if std::env::var("SETUP_TEST_MODE").is_ok_and(|m| m == "uninstall") {
        return Mode::Uninstall;
    }
    if by_flag || by_name { Mode::Uninstall } else { Mode::Install }
}

fn main() {
    let mode = mode_from_args();
    gpui_kit::application().with_assets(assets::Assets).run(move |cx| {
        gpui_kit::init(cx);
        let _ = cx.text_system().add_fonts(vec![
            Cow::Borrowed(assets::FONT_SANS),
            Cow::Borrowed(assets::FONT_MONO),
            Cow::Borrowed(assets::FONT_MONO_BOLD),
        ]);
        if let Err(e) = ThemeRegistry::global_mut(cx).load_themes_from_str(assets::THEME_JSON) {
            eprintln!("theme: {e}");
        }

        // Same light/dark as the app when it has been used before, else the system's.
        let system_dark = matches!(cx.window_appearance(), WindowAppearance::Dark | WindowAppearance::VibrantDark);
        let dark = Settings::load().theme.map(|t| t == ThemeChoice::Dark).unwrap_or(system_dark);
        #[cfg(debug_assertions)]
        let dark = std::env::var("SETUP_TEST_DARK").map(|v| v == "1").unwrap_or(dark);
        apply_theme(dark, cx);

        let options = WindowOptions {
            window_bounds: Some(WindowBounds::centered(None, size(px(720.), px(500.)), cx)),
            is_resizable: false,
            is_minimizable: true,
            titlebar: Some(TitlebarOptions {
                title: Some(match mode {
                    Mode::Install => "Clichat Setup".into(),
                    Mode::Uninstall => "Uninstall Clichat".into(),
                }),
                ..gpui_kit::component::TitleBar::title_bar_options()
            }),
            window_background: WindowBackgroundAppearance::Opaque,
            app_id: Some(format!("{}-setup", clichat_core::platform::APP_ID)),
            ..Default::default()
        };
        gpui_kit::open_window(options, cx, move |window, cx| {
            cx.new(|cx| {
                #[allow(unused_mut)]
                let update = std::env::args().any(|a| a == "--update");
                let mut w = Wizard::new(mode, update, dark, window, cx);
                if w.auto {
                    w.start(cx);
                }
                // SETUP_TEST_STEP=run: do the real job without clicking through.
                #[cfg(debug_assertions)]
                if std::env::var("SETUP_TEST_STEP").is_ok_and(|s| s == "run") {
                    w.start(cx);
                }
                w
            })
        })
        .detach_and_log_err(cx);
    });
}

fn apply_theme(dark: bool, cx: &mut App) {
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
    Theme::change(if dark { ThemeMode::Dark } else { ThemeMode::Light }, None, cx);
}
