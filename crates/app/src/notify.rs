// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 gillandghaz and Clichat contributors

//! Desktop notifications, shown when Claude finishes or needs an answer while
//! the window is in the background.

use clichat_core::platform;

/// Windows identity for the notifications ("AppUserModelID").
#[cfg(windows)]
pub const AUMID: &str = "Clichat.Clichat";

/// Makes notifications show "Clichat" and its icon. On Windows an unpackaged
/// app registers its identity under HKCU (removed again by the uninstaller).
pub fn register() {
    let icon = platform::app_data_dir().join("icon.png");
    if !icon.exists() {
        let _ = std::fs::create_dir_all(platform::app_data_dir());
        let _ = std::fs::write(&icon, crate::assets::LOGO_PNG);
    }
    #[cfg(windows)]
    {
        use winreg::{RegKey, enums::HKEY_CURRENT_USER};
        if let Ok((key, _)) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(format!(r"Software\Classes\AppUserModelId\{AUMID}")) {
            let _ = key.set_value("DisplayName", &platform::APP_NAME);
            let _ = key.set_value("IconUri", &icon.display().to_string());
        }
    }
}

/// Shows one notification without blocking the UI.
pub fn show(title: String, body: String) {
    std::thread::spawn(move || {
        let mut n = notify_rust::Notification::new();
        n.summary(&title).body(&body);
        #[cfg(windows)]
        n.app_id(AUMID);
        #[cfg(not(windows))]
        n.appname(platform::APP_NAME).icon(&platform::app_data_dir().join("icon.png").display().to_string());
        let _ = n.show();
    });
}
