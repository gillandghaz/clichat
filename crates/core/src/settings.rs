// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 gillandghaz and Clichat contributors

//! The app's own preferences, saved as JSON in [`platform::app_data_dir`].
//! (Claude Code's data in `~/.claude` is never stored here.)

use crate::platform;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    Light,
    Dark,
}

/// A model as listed by the CLI's handshake.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ModelInfo {
    pub value: String,
    pub display_name: String,
    pub description: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// `None` until the first launch picks one from the system setting.
    pub theme: Option<Theme>,
    pub permission_mode: String,
    /// `"default"` or a model alias / ID.
    pub model: String,
    /// Effort level (`low` … `max`); empty for the model's own default.
    pub effort: String,
    pub cwd: Option<PathBuf>,
    /// Sidebar shows working folders (a tree) instead of the flat chat list.
    pub folder_view: bool,
    pub starred: Vec<String>,
    pub sidebar_hidden: bool,
    /// No desktop notifications.
    pub quiet: bool,
    /// Never ask GitHub for a newer version.
    pub no_update_checks: bool,
    /// Don't continue by itself after a usage limit or a connection problem.
    pub no_auto_continue: bool,
    /// A version the person chose to skip; it is not offered again.
    pub skip_version: Option<String>,
    /// Model list from the last CLI handshake, so the picker works before the CLI starts.
    pub models: Vec<ModelInfo>,
}

impl Settings {
    pub fn path() -> PathBuf {
        platform::app_data_dir().join("settings.json")
    }

    pub fn load() -> Self {
        let mut s: Settings = std::fs::read_to_string(Self::path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        if s.permission_mode.is_empty() {
            s.permission_mode = "default".into();
        }
        if s.model.is_empty() {
            s.model = "default".into();
        }
        s
    }

    /// Saves atomically (write to a temp file, then rename) so a crash never corrupts it.
    pub fn save(&self) {
        let path = Self::path();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let tmp = path.with_extension("json.tmp");
        if let Ok(text) = serde_json::to_string_pretty(self)
            && std::fs::write(&tmp, text).is_ok()
        {
            let _ = std::fs::rename(&tmp, &path);
        }
    }

    pub fn is_starred(&self, id: &str) -> bool {
        self.starred.iter().any(|s| s == id)
    }

    pub fn toggle_star(&mut self, id: &str) {
        if let Some(i) = self.starred.iter().position(|s| s == id) {
            self.starred.remove(i);
        } else {
            self.starred.push(id.to_string());
        }
    }
}

/// Parses the `models` array of the CLI handshake.
pub fn models_from_handshake(v: &serde_json::Value) -> Vec<ModelInfo> {
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|m| {
                    Some(ModelInfo {
                        value: m["value"].as_str()?.to_string(),
                        display_name: m["displayName"].as_str().unwrap_or("").to_string(),
                        description: m["description"].as_str().unwrap_or("").to_string(),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_filled_in() {
        let s: Settings = serde_json::from_str("{}").unwrap();
        assert!(s.theme.is_none());
        assert!(!s.folder_view);
    }

    #[test]
    fn star_toggles() {
        let mut s = Settings::default();
        s.toggle_star("a");
        assert!(s.is_starred("a"));
        s.toggle_star("a");
        assert!(!s.is_starred("a"));
    }
}
