// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 gillandghaz and Clichat contributors

//! Startup check: is the CLI installed, is the user signed in, which plan, and
//! when does the sign-in expire. Uses `claude auth status --json`, which works offline.

use crate::cli;
use crate::errors::{CoreError, ErrorKind};
use serde::Deserialize;
use std::time::Duration;

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthStatus {
    #[serde(default)]
    pub logged_in: bool,
    /// e.g. "claude.ai" (subscription) or "console" / "apiKey".
    #[serde(default)]
    pub auth_method: Option<String>,
    /// e.g. "pro", "max", "free", "team", "enterprise".
    #[serde(default)]
    pub subscription_type: Option<String>,
    #[serde(default)]
    pub plan_tier: Option<String>,
    /// ISO 8601 time the sign-in expires.
    #[serde(default)]
    pub login_expires_at: Option<String>,
    /// `claude --version` output, filled in by [`check`].
    #[serde(skip)]
    pub version: String,
}

impl AuthStatus {
    /// Seconds until the sign-in expires (negative when it already has).
    pub fn expires_in(&self) -> Option<i64> {
        let t: jiff::Timestamp = self.login_expires_at.as_deref()?.parse().ok()?;
        Some(t.as_second() - jiff::Timestamp::now().as_second())
    }

    pub fn expires_at_local(&self) -> Option<String> {
        let t: jiff::Timestamp = self.login_expires_at.as_deref()?.parse().ok()?;
        Some(t.to_zoned_datetime(jiff::tz::TimeZone::system()).strftime("%a %b %-d, %-I:%M %p").to_string())
    }

    fn plan(&self) -> String {
        self.subscription_type.clone().or_else(|| self.plan_tier.clone()).unwrap_or_default().to_lowercase()
    }

    /// The blocking problem with this sign-in, if any.
    pub fn problem(&self) -> Option<ErrorKind> {
        if !self.logged_in {
            return Some(ErrorKind::SignedOut);
        }
        if self.expires_in().is_some_and(|s| s <= 0) {
            return Some(ErrorKind::LoginExpired);
        }
        let subscription = self.auth_method.as_deref().is_none_or(|m| m.contains("claude.ai"));
        if subscription && self.plan() == "free" {
            return Some(ErrorKind::PlanNotIncluded);
        }
        None
    }

    /// True when the sign-in expires within five days (worth a warning).
    pub fn expires_soon(&self) -> bool {
        self.expires_in().is_some_and(|s| s > 0 && s < 5 * 86_400)
    }

    /// "Pro", "Max", "API" … for display.
    pub fn plan_label(&self) -> String {
        let p = self.plan();
        if p.is_empty() {
            return if self.auth_method.as_deref().is_some_and(|m| !m.contains("claude.ai")) { "API".into() } else { String::new() };
        }
        let mut c = p.chars();
        c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
    }
}

/// Runs the startup check.
pub fn check() -> Result<AuthStatus, CoreError> {
    let version = cli::run(&["--version"], None, Duration::from_secs(20))?;
    if !version.success {
        return Err(CoreError::CliStartFailed(version.stderr.trim().to_string()));
    }
    let out = cli::run(&["auth", "status", "--json"], None, Duration::from_secs(30))?;
    let mut status: AuthStatus = serde_json::from_str(out.stdout.trim()).map_err(|_| {
        CoreError::Unknown(format!("Unexpected output from `claude auth status`: {}{}", out.stdout.trim(), out.stderr.trim()))
    })?;
    status.version = version.stdout.trim().to_string();
    Ok(status)
}

/// Opens a terminal running `claude auth login`.
pub fn open_login() -> Result<(), String> {
    crate::platform::open_in_terminal(&format!("{} auth login", crate::platform::claude_bin()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(j: &str) -> AuthStatus {
        serde_json::from_str(j).unwrap()
    }

    #[test]
    fn free_subscription_is_blocked() {
        let s = parse(r#"{"loggedIn":true,"authMethod":"claude.ai","subscriptionType":"free"}"#);
        assert_eq!(s.problem(), Some(ErrorKind::PlanNotIncluded));
    }

    #[test]
    fn pro_is_fine_and_labelled() {
        let s = parse(r#"{"loggedIn":true,"authMethod":"claude.ai","subscriptionType":"pro","loginExpiresAt":"2999-01-01T00:00:00Z"}"#);
        assert_eq!(s.problem(), None);
        assert_eq!(s.plan_label(), "Pro");
        assert!(!s.expires_soon());
    }

    #[test]
    fn signed_out_and_expired() {
        assert_eq!(parse(r#"{"loggedIn":false}"#).problem(), Some(ErrorKind::SignedOut));
        let s = parse(r#"{"loggedIn":true,"subscriptionType":"max","loginExpiresAt":"2000-01-01T00:00:00Z"}"#);
        assert_eq!(s.problem(), Some(ErrorKind::LoginExpired));
    }
}
