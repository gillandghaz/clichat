// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 gillandghaz and Clichat contributors

//! Turning every failure into something a person can act on.
//!
//! Errors reach us from many places: starting the CLI, the sign-in check, API
//! errors inside the event stream, the final `result` event, stderr when the
//! process dies, and the file system. All of them end up as an [`ErrorKind`],
//! and [`explain`] turns a kind into a title, a cause, the steps that fix it,
//! and the buttons the UI should offer.

use std::fmt;

/// Errors raised by this crate's own operations.
#[derive(Debug, Clone)]
pub enum CoreError {
    /// `claude` isn't installed or isn't on PATH.
    CliMissing(String),
    /// `claude` exists but couldn't be started.
    CliStartFailed(String),
    /// A CLI call didn't finish in time.
    CliTimeout(String),
    /// The working folder doesn't exist.
    FolderMissing(String),
    /// Writing to the CLI failed because the process has ended.
    ProcessGone(String),
    /// Anything else (file system, unexpected output, …).
    Unknown(String),
}

impl CoreError {
    pub fn from_spawn(e: std::io::Error) -> Self {
        if e.kind() == std::io::ErrorKind::NotFound {
            CoreError::CliMissing(e.to_string())
        } else {
            CoreError::CliStartFailed(e.to_string())
        }
    }

    pub fn kind(&self) -> ErrorKind {
        match self {
            CoreError::CliMissing(_) => ErrorKind::CliMissing,
            CoreError::CliStartFailed(d) => match classify(d) {
                ErrorKind::Unknown => ErrorKind::CliStartFailed,
                k => k,
            },
            CoreError::CliTimeout(_) => ErrorKind::CliTimeout,
            CoreError::FolderMissing(p) => ErrorKind::FolderMissing(p.clone()),
            CoreError::ProcessGone(_) => ErrorKind::ProcessCrashed,
            CoreError::Unknown(d) => classify(d),
        }
    }
}

impl fmt::Display for CoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CoreError::CliMissing(d) => write!(f, "claude CLI not found: {d}"),
            CoreError::CliStartFailed(d) => write!(f, "couldn't start claude: {d}"),
            CoreError::CliTimeout(d) => write!(f, "`{d}` didn't answer in time"),
            CoreError::FolderMissing(p) => write!(f, "folder not found: {p}"),
            CoreError::ProcessGone(d) => write!(f, "the claude process has ended: {d}"),
            CoreError::Unknown(d) => write!(f, "{d}"),
        }
    }
}

impl std::error::Error for CoreError {}

/// What went wrong, in terms of what the person can do about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErrorKind {
    CliMissing,
    CliStartFailed,
    CliTimeout,
    SignedOut,
    LoginExpired,
    /// The account's plan doesn't include Claude Code.
    PlanNotIncluded,
    /// Plan usage limit reached; reset time in Unix seconds when known.
    UsageLimit(Option<i64>),
    /// API (Console) account out of credit.
    CreditsLow,
    Offline,
    Network,
    /// Anthropic's servers are overloaded or failed temporarily.
    ServerBusy,
    ModelUnavailable,
    ContextTooLong,
    ImageTooLarge,
    FolderMissing(String),
    AccessDenied,
    ProcessCrashed,
    Unknown,
}

/// A button the UI offers next to an error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fix {
    Retry,
    SignIn,
    CheckAgain,
    NewChat,
    Compact,
    UseDefaultModel,
    ChooseFolder,
    OpenUrl {
        label: &'static str,
        url: &'static str,
    },
    /// Download and verify the offered version.
    Update,
    /// Close Clichat and install the downloaded version.
    RestartToUpdate,
    /// Open the offered version's release notes.
    ReleaseNotes,
    /// Don't offer this version again.
    SkipUpdate,
}

/// An error ready to show: title, cause, steps and buttons.
#[derive(Debug, Clone)]
pub struct Explained {
    pub kind: ErrorKind,
    pub title: String,
    pub body: String,
    pub steps: Vec<String>,
    pub fixes: Vec<Fix>,
    /// The raw text, for the "Details" disclosure and "Copy details".
    pub detail: String,
}

fn has(text: &str, needles: &[&str]) -> bool {
    needles.iter().any(|n| text.contains(n))
}

/// Recognises an error from the text the CLI or the OS produced.
pub fn classify(raw: &str) -> ErrorKind {
    let t = raw.to_lowercase();

    if has(
        &t,
        &[
            "usage limit reached",
            "usage limit",
            "limit reached",
            // Current wording: "You've hit your 5-hour limit · resets 5:10pm (Asia/Bangkok)".
            "hit your",
            "5-hour limit",
            "weekly limit",
            "rate_limit_error",
            "rate limit",
            "api error: 429",
            "too many requests",
        ],
    ) {
        return ErrorKind::UsageLimit(limit_reset(raw));
    }
    if has(&t, &["credit balance is too low", "insufficient credit", "billing"]) {
        return ErrorKind::CreditsLow;
    }
    if has(
        &t,
        &[
            "does not have access to claude code",
            "doesn't have access to claude code",
            "not available on your plan",
            "upgrade to claude pro",
            "upgrade your plan",
            "requires a pro",
            "requires a max",
            "free plan",
            "subscription required",
        ],
    ) {
        return ErrorKind::PlanNotIncluded;
    }
    if has(&t, &["token has expired", "token expired", "session expired", "login expired", "oauth token has expired"]) {
        return ErrorKind::LoginExpired;
    }
    if has(
        &t,
        &[
            "invalid api key",
            "please run /login",
            "not logged in",
            "not authenticated",
            "authentication_error",
            "unauthorized",
            "api error: 401",
            "invalid x-api-key",
        ],
    ) {
        return ErrorKind::SignedOut;
    }
    if has(&t, &["prompt is too long", "context length", "context window", "too many tokens", "maximum context"]) {
        return ErrorKind::ContextTooLong;
    }
    if has(&t, &["image exceeds", "image is too large", "image too large", "larger than 5 mb", "image dimensions"]) {
        return ErrorKind::ImageTooLarge;
    }
    if has(&t, &["model not found", "not_found_error", "unknown model", "invalid model", "model is not available", "api error: 404"]) {
        return ErrorKind::ModelUnavailable;
    }
    if has(&t, &["overloaded", "api error: 5", "internal server error", "api_error", "service unavailable", "bad gateway"]) {
        return ErrorKind::ServerBusy;
    }
    if has(
        &t,
        &[
            "enotfound",
            "econnrefused",
            "econnreset",
            "etimedout",
            "eai_again",
            "fetch failed",
            "network",
            "connection error",
            "getaddrinfo",
            "socket hang up",
            "unable to connect",
            "certificate",
            "proxy",
            "timed out",
            "timeout",
        ],
    ) {
        return ErrorKind::Network;
    }
    if has(&t, &["permission denied", "access is denied", "eacces", "eperm", "operation not permitted"]) {
        return ErrorKind::AccessDenied;
    }
    if has(&t, &["is not recognized as", "command not found", "no such file or directory (os error 2)", "program not found"]) {
        return ErrorKind::CliMissing;
    }
    ErrorKind::Unknown
}

/// Reset time from "Claude AI usage limit reached|1797336000" style messages.
pub fn limit_reset(raw: &str) -> Option<i64> {
    // Older CLIs: "Claude AI usage limit reached|1765000000".
    let stamped = raw
        .split('|')
        .nth(1)
        .and_then(|s| s.trim().split(|c: char| !c.is_ascii_digit()).next())
        .and_then(|s| s.parse::<i64>().ok())
        .filter(|&t| t > 1_000_000_000);
    // Current ones: "… · resets 5:10pm (Asia/Bangkok)", "resets 3am", "resets Dec 18, 3am".
    stamped.or_else(|| {
        let at = raw.to_lowercase().find("resets")?;
        crate::usage::parse_reset(raw[at + "resets".len()..].trim(), &jiff::ZonedDateTime::now())
    })
}

/// Local time like "3:40 PM" or "Thu 9:00 AM" for a Unix timestamp.
pub fn format_reset(ts: i64) -> String {
    let Ok(t) = jiff::Timestamp::from_second(ts) else { return "later".into() };
    let tz = jiff::tz::TimeZone::system();
    let t = t.to_zoned_datetime(tz.clone());
    let today = jiff::Timestamp::now().to_zoned_datetime(tz).date();
    if t.date() == today { t.strftime("%-I:%M %p").to_string() } else { t.strftime("%a %-I:%M %p").to_string() }
}

const INSTALL_URL: &str = "https://code.claude.com/docs/en/setup";
const PLANS_URL: &str = "https://claude.ai/upgrade";
const BILLING_URL: &str = "https://platform.claude.com/spending/billing";
const STATUS_URL: &str = "https://status.claude.com";

/// Title, cause, steps and buttons for a kind of error.
pub fn explain(kind: ErrorKind, detail: impl Into<String>) -> Explained {
    let detail = detail.into();
    let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    let (title, body, steps, fixes) = match &kind {
        ErrorKind::CliMissing => (
            "Claude Code isn't installed".into(),
            "This app runs the Claude Code CLI, but the `claude` command wasn't found on this computer.".into(),
            if cfg!(windows) {
                s(&["Install it with: winget install Anthropic.ClaudeCode", "Close and reopen this app."])
            } else {
                s(&["Install it with: curl -fsSL https://claude.ai/install.sh | bash", "Close and reopen this app."])
            },
            vec![Fix::OpenUrl { label: "Installation guide", url: INSTALL_URL }, Fix::CheckAgain],
        ),
        ErrorKind::CliStartFailed => (
            "Claude Code couldn't start".into(),
            "The `claude` command exists but didn't start. It may be damaged or blocked by security software.".into(),
            s(&["Run `claude --version` in a terminal to see the full error.", "Reinstall Claude Code if it doesn't run there either."]),
            vec![Fix::CheckAgain, Fix::OpenUrl { label: "Installation guide", url: INSTALL_URL }],
        ),
        ErrorKind::CliTimeout => (
            "Claude Code isn't responding".into(),
            "The CLI didn't answer in time. It may be updating itself or stuck.".into(),
            s(&["Wait a moment and try again.", "If it keeps happening, run `claude --version` in a terminal."]),
            vec![Fix::Retry],
        ),
        ErrorKind::SignedOut => (
            "You're signed out of Claude".into(),
            "Claude Code needs you to sign in before it can answer.".into(),
            s(&["Choose Sign in: a terminal opens and your browser asks you to log in.", "Come back here and choose Check again."]),
            vec![Fix::SignIn, Fix::CheckAgain],
        ),
        ErrorKind::LoginExpired => (
            "Your sign-in has expired".into(),
            "Claude Code sign-ins last a limited time. Sign in again to keep chatting.".into(),
            s(&["Choose Sign in and finish the login in your browser.", "Then choose Check again."]),
            vec![Fix::SignIn, Fix::CheckAgain],
        ),
        ErrorKind::PlanNotIncluded => (
            "Your plan doesn't include Claude Code".into(),
            "Claude Code needs a Claude Pro or Max plan, or an Anthropic API account. The Free plan can't use it.".into(),
            s(&["Upgrade to Pro or Max, or sign in with an account that has it.", "After upgrading, sign in again."]),
            vec![Fix::OpenUrl { label: "See plans", url: PLANS_URL }, Fix::SignIn],
        ),
        ErrorKind::UsageLimit(reset) => (
            "Usage limit reached".into(),
            match reset {
                Some(t) => format!("You've used your plan's allowance for now. It resets at {}.", format_reset(*t)),
                None => "You've used your plan's allowance for now. It resets after a few hours.".into(),
            },
            s(&["Wait until the limit resets, then try again.", "A smaller model (Haiku or Sonnet) uses less of the allowance."]),
            vec![Fix::Retry, Fix::OpenUrl { label: "See plans", url: PLANS_URL }],
        ),
        ErrorKind::CreditsLow => (
            "API credit balance is too low".into(),
            "You're signed in with an Anthropic API account, and it has run out of credit.".into(),
            s(&["Add credit in the Anthropic Console.", "Or sign in with a Claude Pro or Max account instead."]),
            vec![Fix::OpenUrl { label: "Open billing", url: BILLING_URL }, Fix::SignIn],
        ),
        ErrorKind::Offline => (
            "You're offline".into(),
            "This computer isn't connected to the internet, so Claude can't be reached.".into(),
            s(&["Check your Wi-Fi or cable.", "Try again once you're back online."]),
            vec![Fix::Retry],
        ),
        ErrorKind::Network => (
            "Can't reach Claude".into(),
            "The request didn't get through. The connection dropped, or a VPN, proxy or firewall is blocking it.".into(),
            s(&["Check your internet connection.", "Turn off the VPN or proxy, or allow api.anthropic.com through it.", "Try again."]),
            vec![Fix::Retry],
        ),
        ErrorKind::ServerBusy => (
            "Claude is busy right now".into(),
            "Anthropic's servers are overloaded or had a temporary error. This usually clears up within a few minutes.".into(),
            s(&["Wait a minute and try again.", "Check the status page if it keeps happening."]),
            vec![Fix::Retry, Fix::OpenUrl { label: "Status page", url: STATUS_URL }],
        ),
        ErrorKind::ModelUnavailable => (
            "That model isn't available".into(),
            "The selected model can't be used with your account, or its name is wrong.".into(),
            s(&["Switch back to the default model and try again."]),
            vec![Fix::UseDefaultModel, Fix::Retry],
        ),
        ErrorKind::ContextTooLong => (
            "This chat is too long".into(),
            "The conversation no longer fits in the model's memory.".into(),
            s(&["Compact the chat: Claude summarises older messages and continues.", "Or start a new chat."]),
            vec![Fix::Compact, Fix::NewChat],
        ),
        ErrorKind::ImageTooLarge => (
            "Image can't be sent".into(),
            "Images must be under 5 MB and at most 8000 × 8000 pixels.".into(),
            s(&["Resize or compress the image, then attach it again."]),
            vec![],
        ),
        ErrorKind::FolderMissing(p) => (
            "Working folder not found".into(),
            format!("The folder {p} doesn't exist anymore, so Claude can't work in it."),
            s(&["Choose another working folder."]),
            vec![Fix::ChooseFolder],
        ),
        ErrorKind::AccessDenied => (
            "Access denied".into(),
            "The system blocked access to a file or folder Claude needed.".into(),
            s(&["Make sure the file isn't open in another program.", "Choose a working folder you own."]),
            vec![Fix::Retry, Fix::ChooseFolder],
        ),
        ErrorKind::ProcessCrashed => (
            "Claude Code stopped unexpectedly".into(),
            "The CLI process ended before finishing. The details below show its last output.".into(),
            s(&["Try again; the chat continues where it stopped.", "If it keeps happening, update Claude Code."]),
            vec![Fix::Retry],
        ),
        ErrorKind::Unknown => (
            "Something went wrong".into(),
            "Claude Code reported an error this app doesn't recognise. The details below show the original message.".into(),
            s(&["Try again.", "If it keeps happening, copy the details and search for them."]),
            vec![Fix::Retry],
        ),
    };
    Explained { kind, title, body, steps, fixes, detail }
}

#[cfg(test)]
mod tests {
    #[test]
    fn recognises_todays_limit_messages() {
        for raw in
            ["You've hit your 5-hour limit · resets 5:10pm (Asia/Bangkok)", "You've hit your weekly limit · resets 3am (Asia/Bangkok)"]
        {
            match classify(raw) {
                ErrorKind::UsageLimit(Some(at)) => assert!(at > jiff::Timestamp::now().as_second() - 60, "reset should be ahead: {raw}"),
                other => panic!("{raw} → {other:?}"),
            }
        }
        assert!(matches!(classify("Claude AI usage limit reached|1765000000"), ErrorKind::UsageLimit(Some(1765000000))));
    }

    use super::*;

    #[test]
    fn recognises_common_failures() {
        assert_eq!(classify("Invalid API key · Please run /login"), ErrorKind::SignedOut);
        assert_eq!(classify("OAuth token has expired"), ErrorKind::LoginExpired);
        assert_eq!(classify("Credit balance is too low"), ErrorKind::CreditsLow);
        assert_eq!(classify("API Error: 529 {\"type\":\"overloaded_error\"}"), ErrorKind::ServerBusy);
        assert_eq!(classify("API Error: Connection error. (fetch failed)"), ErrorKind::Network);
        assert_eq!(classify("getaddrinfo ENOTFOUND api.anthropic.com"), ErrorKind::Network);
        assert_eq!(classify("Prompt is too long"), ErrorKind::ContextTooLong);
        assert_eq!(classify("Your organization does not have access to Claude Code"), ErrorKind::PlanNotIncluded);
        assert_eq!(classify("'claude' is not recognized as an internal or external command"), ErrorKind::CliMissing);
        assert_eq!(classify("something odd"), ErrorKind::Unknown);
    }

    #[test]
    fn usage_limit_carries_reset_time() {
        assert_eq!(classify("Claude AI usage limit reached|1797336000"), ErrorKind::UsageLimit(Some(1797336000)));
        assert_eq!(classify("rate_limit_error"), ErrorKind::UsageLimit(None));
    }

    #[test]
    fn every_kind_has_copy_and_a_way_forward() {
        for k in [
            ErrorKind::CliMissing,
            ErrorKind::SignedOut,
            ErrorKind::PlanNotIncluded,
            ErrorKind::UsageLimit(None),
            ErrorKind::Network,
            ErrorKind::ServerBusy,
            ErrorKind::ContextTooLong,
            ErrorKind::FolderMissing("x".into()),
            ErrorKind::ProcessCrashed,
            ErrorKind::Unknown,
        ] {
            let e = explain(k, "raw");
            assert!(!e.title.is_empty() && !e.body.is_empty() && !e.steps.is_empty());
        }
    }

    #[test]
    fn spawn_not_found_means_cli_missing() {
        let e = CoreError::from_spawn(std::io::Error::from(std::io::ErrorKind::NotFound));
        assert_eq!(e.kind(), ErrorKind::CliMissing);
    }
}
