// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 gillandghaz and Clichat contributors

//! The main window: history sidebar, conversation, composer.

// `Explained` errors are built once per failure and shown straight away;
// boxing them would only add noise to every call site.
#![allow(clippy::result_large_err)]

use crate::style::{Palette, icon, palette};
use crate::{FindInChat, NewChat, StopClaude, ToggleSidebar};
use clichat_core::auth::{self, AuthStatus};
use clichat_core::cli::{self, CliEvent, CliSession, StartOptions};
use clichat_core::conversation::{Conversation, Item, Permission, PermissionKind, Signal, ToolCall, tool_brief, tool_icon};
use clichat_core::errors::{self, ErrorKind, Explained, Fix};
use clichat_core::platform;
use clichat_core::sessions::{self, SessionInfo};
use clichat_core::settings::{Settings, Theme as ThemeChoice, models_from_handshake};
use clichat_core::update::{self, Release};
use clichat_core::usage::{self, Usage};
use gpui_kit::component::Sizable;
use gpui_kit::component::button::*;
use gpui_kit::component::input::{InputEvent, Textarea, TextareaState};
use gpui_kit::component::text::TextView;
use gpui_kit::prelude::*;
use gpui_kit::*;
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::{Duration, Instant};

mod copy;
mod features;
mod layout;
mod tooltip;
mod view;

use features::{Attachment, Find, Menu, Popup, Renaming};

/// The chat that's open (or being started).
#[derive(Clone, Default)]
struct OpenSession {
    id: Option<String>,
    project: Option<String>,
    title: Option<String>,
    title_source: Option<String>,
    title_requested: bool,
    first_prompt: String,
}

/// A message typed while Claude was working: sent when it finishes (Enter),
/// or slipped into the running task at its next step (Ctrl+Enter).
#[derive(Clone)]
struct Queued {
    text: String,
    names: Vec<String>,
    image_count: usize,
    msg: Value,
}

/// The CLI is retrying a request: until when, and which attempt.
#[derive(Clone)]
struct Retry {
    until: Instant,
    attempt: u64,
    max: u64,
}

/// Continuing by itself after the turn failed: at what time (Unix seconds),
/// which attempt, and whether it waits for a usage limit to reset.
#[derive(Clone)]
pub(super) struct Resume {
    pub(super) at: i64,
    pub(super) attempt: u32,
    pub(super) limit: bool,
}

/// The Settings update button, like a game launcher's: checking, the result,
/// then installing.
#[derive(Clone, PartialEq)]
pub(super) enum UpdateUi {
    Idle,
    Checking,
    UpToDate,
    Available(String, String),
    Installing(String),
    /// Downloaded and checked; installs when Clichat restarts.
    Ready(String),
    Failed(String),
}

/// Waits between automatic attempts after connection or server failures.
const RESUME_WAITS: [i64; 5] = [10, 30, 60, 120, 300];

/// A warning strip under the header (signed out, offline, limit…).
#[derive(Clone)]
struct Banner {
    key: &'static str,
    bad: bool,
    icon: &'static str,
    text: String,
    fixes: Vec<Fix>,
}

pub struct ChatApp {
    settings: Settings,
    cwd: PathBuf,
    conv: Conversation,
    cli: Option<CliSession>,
    /// Incremented per process, so events from an old process are ignored.
    generation: u64,
    running: bool,
    status: String,
    /// When the running turn started, for the stopwatch in the status line.
    turn_started: Option<Instant>,
    /// Messages waiting for Claude to finish.
    queue: Vec<Queued>,
    /// Messages handed to the running turn (Ctrl+Enter), by uuid, until Claude
    /// receives them; they join the chat at that point.
    sent: Vec<(String, Queued)>,
    /// The repaint timer for the status line is running.
    ticking: bool,
    /// A newer version on offer, and when GitHub was last asked.
    new_release: Option<Release>,
    update_checked: Option<Instant>,
    /// The CLI's own retry in progress.
    retry: Option<Retry>,
    pub(super) update_ui: UpdateUi,
    /// The checked setup file waiting for a restart.
    ready_setup: Option<std::path::PathBuf>,
    /// Esc paused auto-continue; the next message you send turns it back on.
    pub(super) auto_paused: bool,
    /// The automatic continue planned after a failed turn.
    pub(super) resume: Option<Resume>,
    resume_attempts: u32,
    session: OpenSession,
    sessions: Vec<SessionInfo>,
    sessions_loaded: bool,
    auth: Option<AuthStatus>,
    /// Why the sign-in check couldn't run (e.g. Claude Code isn't installed).
    auth_error: Option<String>,
    banners: Vec<Banner>,
    stderr_tail: Vec<String>,
    last_send: Option<Value>,
    expanded_tools: HashSet<String>,
    /// When each running tool row first appeared, for its stopwatch when the
    /// CLI sends no progress reports (it only does for long-running tools).
    tool_seen: RefCell<HashMap<String, Instant>>,
    input: Entity<TextareaState>,
    /// Virtualised message list: only visible messages are measured and drawn.
    list: ListState,
    focus: FocusHandle,
    /// Open picker (folder, permission mode, model).
    popup: Option<Popup>,
    /// @-mention / slash-command menu above the composer.
    menu: Option<Menu>,
    /// Slash commands from the CLI handshake: (name, description).
    commands: Vec<(String, String)>,
    attachments: Vec<Attachment>,
    find: Option<Find>,
    renaming: Option<Renaming>,
    confirm_delete: Option<String>,
    /// A setting that only applies at process start changed mid-turn.
    restart_needed: bool,
    /// Whether the window has focus; notifications only show when it doesn't.
    window_active: bool,
    /// Full-text search over every chat: id → snippet, for `content_query`.
    content_hits: std::collections::HashMap<String, String>,
    content_query: String,
    content_gen: u64,
    /// Folders opened in the sidebar's folder tree (lowercase paths).
    open_folders: HashSet<String>,
    /// Conversation item to briefly highlight after a jump.
    flash: Option<usize>,
    /// Banners the user closed ("key:text"); they stay hidden until their text changes.
    dismissed: HashSet<String>,
    /// Plan usage shown under the composer; refreshed by polling and live events.
    usage: Usage,
    usage_checked: Option<Instant>,
    auth_checked: Option<Instant>,
    /// "Search chats" box in the sidebar.
    session_filter: Entity<gpui_kit::component::input::InputState>,
}

impl ChatApp {
    pub fn new(settings: Settings, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| {
            TextareaState::new(window, cx).auto_grow(1, 12).submit_on_enter(true).placeholder("Message Claude, @ for files, / for commands")
        });
        cx.subscribe_in(&input, window, Self::on_input).detach();
        let session_filter = cx.new(|cx| gpui_kit::component::input::InputState::new(window, cx).placeholder("Search titles and messages"));
        cx.subscribe(&session_filter, |this, _, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                this.search_content(cx);
            }
            cx.notify();
        })
        .detach();

        let cwd = settings.cwd.clone().filter(|p| p.is_dir()).unwrap_or_else(platform::home_dir);

        let mut this = Self {
            settings,
            cwd,
            conv: Conversation::default(),
            cli: None,
            generation: 0,
            running: false,
            status: String::new(),
            turn_started: None,
            queue: vec![],
            sent: vec![],
            ticking: false,
            new_release: None,
            update_checked: None,
            retry: None,
            update_ui: UpdateUi::Idle,
            ready_setup: None,
            auto_paused: false,
            resume: None,
            resume_attempts: 0,
            session: OpenSession::default(),
            sessions: vec![],
            sessions_loaded: false,
            auth: None,
            auth_error: None,
            banners: vec![],
            stderr_tail: vec![],
            last_send: None,
            expanded_tools: HashSet::new(),
            tool_seen: RefCell::new(HashMap::new()),
            input,
            list: {
                let l = ListState::new(0, ListAlignment::Top, px(1500.));
                // Stick to the newest message while the user is at the bottom.
                l.set_follow_mode(FollowMode::Tail);
                l
            },
            focus: cx.focus_handle(),
            popup: None,
            menu: None,
            commands: vec![],
            attachments: vec![],
            find: None,
            renaming: None,
            confirm_delete: None,
            restart_needed: false,
            window_active: true,
            content_hits: Default::default(),
            content_query: String::new(),
            content_gen: 0,
            open_folders: HashSet::new(),
            flash: None,
            dismissed: HashSet::new(),
            usage: Usage::default(),
            usage_checked: None,
            auth_checked: None,
            session_filter,
        };
        this.refresh_sessions(cx);
        this.check_sign_in(cx);
        this.refresh_usage(cx);
        // Coming back to the window re-checks sign-in and usage (e.g. after `claude auth login`).
        cx.observe_window_activation(window, |this, window, cx| {
            this.window_active = window.is_window_active();
            if window.is_window_active() {
                this.refresh_stale(true, cx);
            }
        })
        .detach();
        // Background refresh: every 2 min while the window is active, every 10 min otherwise.
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(30)).await;
                let alive = this.update_in(cx, |this, window, cx| this.refresh_stale(window.is_window_active(), cx)).is_ok();
                if !alive {
                    break;
                }
            }
        })
        .detach();
        this.input.update(cx, |s, cx| s.focus(window, cx));
        #[cfg(debug_assertions)]
        this.debug_hooks(window, cx);
        this
    }

    /// Debug builds only: drive the UI from env vars for automated checks.
    /// CHAT_TEST_CWD=<dir>, CHAT_TEST_SEND=<message>, CHAT_TEST_OPEN=<title prefix>.
    #[cfg(debug_assertions)]
    fn debug_hooks(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Ok(dir) = std::env::var("CHAT_TEST_CWD") {
            self.cwd = PathBuf::from(dir);
        }
        if let Ok(text) = std::env::var("CHAT_TEST_SEND") {
            self.input.update(cx, |s, cx| s.set_value(text, window, cx));
            self.send(window, cx);
        }
        // CHAT_TEST_RESUME=connection|limit: show a planned automatic continue (far enough away not to fire).
        if let Ok(kind) = std::env::var("CHAT_TEST_RESUME") {
            let limit = kind == "limit";
            let at = jiff::Timestamp::now().as_second() + if limit { 5400 } else { 600 };
            self.resume = Some(Resume { at, attempt: 2, limit });
            self.start_ticker(cx);
        }
        // CHAT_TEST_QUEUE=<message>: types and queues a message 4 s after start (Enter while Claude works).
        if let Ok(text) = std::env::var("CHAT_TEST_QUEUE") {
            cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(Duration::from_secs(4)).await;
                this.update_in(cx, |this, window, cx| {
                    this.input.update(cx, |s, cx| s.set_value(text, window, cx));
                    this.send(window, cx);
                })
                .ok();
            })
            .detach();
        }
        // CHAT_TEST_EXPAND=1: after the chat loads, open every tool box and jump to the first.
        if std::env::var("CHAT_TEST_EXPAND").is_ok() {
            cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(std::time::Duration::from_millis(6000)).await;
                this.update(cx, |this, cx| {
                    let mut first = None;
                    for (i, it) in this.conv.items.iter().enumerate() {
                        if let Item::Activity(tools) = it {
                            first.get_or_insert(i);
                            this.expanded_tools.extend(tools.iter().map(|t| t.id.clone()));
                        }
                    }
                    this.list.remeasure();
                    if let Some(i) = first {
                        this.jump_to(i, cx);
                    }
                })
                .ok();
            })
            .detach();
        }
        // CHAT_TEST_SEARCH=<text>: type into the sidebar search.
        if let Ok(q) = std::env::var("CHAT_TEST_SEARCH") {
            self.session_filter.update(cx, |s, cx| s.set_value(q, window, cx));
            self.search_content(cx);
        }
        // CHAT_TEST_EXPORT=<file>: after the chat loads, write its Markdown there.
        if let Ok(out) = std::env::var("CHAT_TEST_EXPORT") {
            cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(std::time::Duration::from_millis(6000)).await;
                this.update(cx, |this, _| std::fs::write(&out, this.chat_markdown()).ok()).ok();
            })
            .detach();
        }
        // CHAT_TEST_NOTIFY=1: show a sample notification.
        if std::env::var("CHAT_TEST_NOTIFY").is_ok() {
            crate::notify::show("Claude finished: Test".into(), "This is how Clichat tells you a reply is ready.".into());
        }
        // CHAT_TEST_FOLDERS=1: show the sidebar's folder tree with the working folder open.
        if std::env::var("CHAT_TEST_FOLDERS").is_ok() {
            self.settings.folder_view = true;
            self.open_folders.insert(self.cwd.display().to_string().trim_end_matches(['\\', '/']).replace('/', "\\").to_lowercase());
        }
        // CHAT_TEST_MD=1: show a sample reply with code blocks (no Claude call).
        if std::env::var("CHAT_TEST_MD").is_ok() {
            self.conv.add_user("Show me a tiny Rust example", vec![], 0);
            self.conv.push(Item::Assistant {
                msg_id: "sample".into(),
                text: "Here is a minimal example:\n\n```rust\nfn main() {\n    let name = \"Clichat\";\n    println!(\"Hello from {name}!\");\n}\n```\n\nRun it with:\n\n```bash\ncargo run\n```".into(),
                done: true,
            });
            self.conv.end_turn(vec!["2.1 s".into(), "1 step".into()]);
        }
        // CHAT_TEST_TYPE=<text>: put text in the composer without sending (menus).
        if let Ok(text) = std::env::var("CHAT_TEST_TYPE") {
            self.input.update(cx, |s, cx| s.set_value(text, window, cx));
            self.update_menu(cx);
        }
        // CHAT_TEST_POPUP=folder|mode|model: open a picker near the composer.
        if let Ok(kind) = std::env::var("CHAT_TEST_POPUP") {
            let kind = match kind.as_str() {
                "folder" => features::PopupKind::Folder,
                "mode" => features::PopupKind::Mode,
                "settings" => features::PopupKind::Settings,
                "effort" => features::PopupKind::Effort,
                _ => features::PopupKind::Model,
            };
            let (x, y) = match kind {
                features::PopupKind::Folder => (360., 760.),
                features::PopupKind::Mode => (450., 760.),
                features::PopupKind::Model => (530., 760.),
                features::PopupKind::Settings => (40., 800.),
                features::PopupKind::Effort => (640., 760.),
            };
            self.open_popup(kind, point(px(x), px(y)), cx);
        }
        // CHAT_TEST_CHECK=1: press Settings' "Check for updates" at start.
        if std::env::var("CHAT_TEST_CHECK").is_ok() {
            self.check_update_now(cx);
        }
        // CHAT_TEST_READY=<version>: pretend an update was downloaded and checked.
        if let Ok(v) = std::env::var("CHAT_TEST_READY") {
            self.ready_setup = Some(std::env::temp_dir().join("clichat-test-setup.exe"));
            self.update_ui = UpdateUi::Ready(v.clone());
            self.ask_restart(&v);
        }
        // CHAT_TEST_FIND=<query>: open the find bar with a query (after CHAT_TEST_OPEN loads).
        if let Ok(q) = std::env::var("CHAT_TEST_FIND") {
            cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(std::time::Duration::from_millis(6000)).await;
                this.update_in(cx, |this, window, cx| {
                    this.toggle_find(window, cx);
                    if let Some(f) = &this.find {
                        f.input.update(cx, |s, cx| s.set_value(q.clone(), window, cx));
                    }
                    this.run_find(cx);
                })
                .ok();
            })
            .detach();
        }
        // CHAT_TEST_JUMP=<n>: after the chat loads, press Alt+Up n times (negative: Alt+Down).
        if let Some(n) = std::env::var("CHAT_TEST_JUMP").ok().and_then(|v| v.parse::<isize>().ok()) {
            cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(std::time::Duration::from_millis(6000)).await;
                for _ in 0..n.unsigned_abs() {
                    this.update(cx, |this, cx| this.jump_message(if n > 0 { -1 } else { 1 }, cx)).ok();
                    cx.background_executor().timer(std::time::Duration::from_millis(400)).await;
                }
            })
            .detach();
        }
        if let Ok(prefix) = std::env::var("CHAT_TEST_OPEN") {
            cx.spawn_in(window, async move |this, cx| {
                for _ in 0..100 {
                    cx.background_executor().timer(std::time::Duration::from_millis(100)).await;
                    let done = this
                        .update_in(cx, |this, window, cx| {
                            let found = this.sessions.iter().find(|s| s.title.starts_with(&prefix)).cloned();
                            if let Some(s) = found {
                                this.open_session(s, window, cx);
                                true
                            } else {
                                false
                            }
                        })
                        .unwrap_or(true);
                    if done {
                        break;
                    }
                }
            })
            .detach();
        }
    }

    fn colors(&self) -> Palette {
        palette(self.settings.theme == Some(ThemeChoice::Dark))
    }

    /* ------------------------------------------------------------ banners */

    fn set_banner(&mut self, b: Banner) {
        self.banners.retain(|x| x.key != b.key);
        if self.dismissed.contains(&format!("{}:{}", b.key, b.text)) {
            return;
        }
        self.banners.push(b);
    }

    fn clear_banner(&mut self, key: &str) {
        self.banners.retain(|x| x.key != key);
    }

    /// Re-runs checks that are older than their interval.
    fn refresh_stale(&mut self, active: bool, cx: &mut Context<Self>) {
        let old = |t: Option<Instant>, secs: u64| t.is_none_or(|t| t.elapsed() >= Duration::from_secs(secs));
        if active && old(self.auth_checked, 15) {
            self.check_sign_in(cx);
        }
        // A window that just reset reads 0% again: ask right away instead of waiting.
        let now = jiff::Timestamp::now().as_second();
        let reset_passed = self.usage.windows.iter().any(|w| w.resets_in(now) == Some(0));
        if old(self.usage_checked, if active { 120 } else { 600 }) || (reset_passed && old(self.usage_checked, 60)) {
            self.refresh_usage(cx);
        }
        // Once per launch; the Settings button checks again on demand.
        if self.update_checked.is_none() {
            self.check_update(cx);
        }
        // Keeps the "resets in …" countdowns current.
        cx.notify();
    }

    /* ---------------------------------------------------------- updates */

    /// Asks GitHub whether a newer Clichat exists, once when Clichat opens.
    /// Nothing is downloaded until the person presses Update.
    fn check_update(&mut self, cx: &mut Context<Self>) {
        self.update_checked = Some(Instant::now());
        // Development builds only ask when testing, as CHAT_TEST_UPDATE=<pretend installed version>.
        #[cfg(debug_assertions)]
        let current = match std::env::var("CHAT_TEST_UPDATE") {
            Ok(v) => v,
            Err(_) => return,
        };
        #[cfg(not(debug_assertions))]
        let current = update::VERSION.to_string();
        let task = cx.background_spawn(async move { update::check_against(&current).map(|r| (r, current)) });
        cx.spawn(async move |this, cx| {
            // A failed check stays quiet: it is only a courtesy and runs again later.
            if let Ok((Some(r), current)) = task.await {
                this.update(cx, |this, cx| {
                    if this.settings.skip_version.as_deref() != Some(r.version.as_str()) {
                        this.offer_update(r, &current);
                        cx.notify();
                    }
                })
                .ok();
            }
        })
        .detach();
    }

    /// The Settings button: check now, whatever was skipped, and show the
    /// result in place.
    pub(super) fn check_update_now(&mut self, cx: &mut Context<Self>) {
        if matches!(self.update_ui, UpdateUi::Checking | UpdateUi::Installing(_) | UpdateUi::Ready(_)) {
            return;
        }
        self.update_ui = UpdateUi::Checking;
        cx.notify();
        #[cfg(debug_assertions)]
        let current = std::env::var("CHAT_TEST_UPDATE").unwrap_or_else(|_| update::VERSION.to_string());
        #[cfg(not(debug_assertions))]
        let current = update::VERSION.to_string();
        let task = cx.background_spawn(async move {
            // A short pause so the check reads as one, even on a fast connection.
            std::thread::sleep(Duration::from_millis(700));
            update::check_against(&current).map(|r| (r, current))
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                this.update_ui = match result {
                    Ok((Some(r), current)) => {
                        let v = r.version.clone();
                        this.new_release = Some(r);
                        UpdateUi::Available(v, current)
                    }
                    Ok((None, _)) => UpdateUi::UpToDate,
                    Err(why) => UpdateUi::Failed(why),
                };
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn offer_update(&mut self, r: Release, current: &str) {
        self.set_banner(Banner {
            key: "update",
            bad: false,
            icon: "download",
            text: format!("Clichat {} is available. You have {current}.", r.version),
            fixes: vec![Fix::Update, Fix::ReleaseNotes, Fix::SkipUpdate],
        });
        self.new_release = Some(r);
    }

    /// Update: download the setup file, check its size and SHA-256 against the
    /// release, start it in update mode and close; it reopens Clichat.
    /// Downloads and checks the new version in the background (Claude can keep
    /// working), then asks to restart.
    pub(super) fn install_update(&mut self, cx: &mut Context<Self>) {
        let Some(r) = self.new_release.clone() else { return };
        if matches!(self.update_ui, UpdateUi::Installing(_) | UpdateUi::Ready(_)) {
            return;
        }
        self.set_banner(Banner {
            key: "update",
            bad: false,
            icon: "download",
            text: format!("Downloading Clichat {} and checking it…", r.version),
            fixes: vec![],
        });
        self.update_ui = UpdateUi::Installing(r.version.clone());
        cx.notify();
        let version = r.version.clone();
        let task = cx.background_spawn(async move { update::download(&r) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| match result {
                Ok(setup) => {
                    this.ready_setup = Some(setup);
                    this.update_ui = UpdateUi::Ready(version.clone());
                    this.ask_restart(&version);
                    cx.notify();
                }
                Err(why) => {
                    this.set_banner(Banner {
                        key: "update",
                        bad: true,
                        icon: "alert",
                        text: format!("The update didn't finish. {why}"),
                        fixes: vec![Fix::Update, Fix::ReleaseNotes],
                    });
                    this.update_ui = UpdateUi::Failed(why);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn ask_restart(&mut self, version: &str) {
        self.set_banner(Banner {
            key: "update",
            bad: false,
            icon: "check",
            text: format!("Clichat {version} is ready. Restart Clichat to finish updating."),
            fixes: vec![Fix::RestartToUpdate],
        });
    }

    /// Closes Clichat and lets setup install the checked version and reopen it.
    pub(super) fn restart_to_update(&mut self, cx: &mut Context<Self>) {
        let Some(setup) = self.ready_setup.clone() else { return };
        if self.running {
            self.set_banner(Banner {
                key: "update",
                bad: false,
                icon: "check",
                text: "Claude is still working. Let it finish (or press Esc), then restart.".into(),
                fixes: vec![Fix::RestartToUpdate],
            });
            cx.notify();
            return;
        }
        match update::start_setup(&setup) {
            Ok(()) => {
                self.stop_process();
                cx.quit();
            }
            Err(why) => {
                self.ready_setup = None;
                self.update_ui = UpdateUi::Failed(why.clone());
                self.set_banner(Banner {
                    key: "update",
                    bad: true,
                    icon: "alert",
                    text: format!("The update didn't start. {why}"),
                    fixes: vec![Fix::Update, Fix::ReleaseNotes],
                });
                cx.notify();
            }
        }
    }

    /// Reads plan usage with the CLI's local `/usage` (no tokens used).
    fn refresh_usage(&mut self, cx: &mut Context<Self>) {
        self.usage_checked = Some(Instant::now());
        let task = cx.background_spawn(async move { usage::fetch() });
        cx.spawn(async move |this, cx| {
            if let Ok(u) = task.await {
                this.update(cx, |this, cx| {
                    this.usage = u;
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
    }

    /// After "Sign in", watch for the login to finish (every 4 s, up to 3 min).
    fn watch_sign_in(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            for _ in 0..45 {
                cx.background_executor().timer(Duration::from_secs(4)).await;
                let task = cx.background_spawn(async move { auth::check() });
                let ok = matches!(task.await, Ok(ref s) if s.problem().is_none() && !s.expires_soon());
                if ok {
                    this.update(cx, |this, cx| {
                        this.check_sign_in(cx);
                        this.refresh_usage(cx);
                    })
                    .ok();
                    break;
                }
            }
        })
        .detach();
    }

    /// Startup check: CLI installed? signed in? plan? expiring?
    fn check_sign_in(&mut self, cx: &mut Context<Self>) {
        self.auth_checked = Some(Instant::now());
        let task = cx.background_spawn(async move { auth::check() });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                this.clear_banner("auth");
                match result {
                    Ok(status) => {
                        if let Some(kind) = status.problem() {
                            let e = errors::explain(kind, "");
                            this.set_banner(Banner {
                                key: "auth",
                                bad: true,
                                icon: "login",
                                text: format!("{}. {}", e.title.trim_end_matches('.'), e.body),
                                fixes: e.fixes,
                            });
                        } else if status.expires_soon() {
                            let when = status.expires_at_local().unwrap_or_else(|| "soon".into());
                            this.set_banner(Banner {
                                key: "auth",
                                bad: false,
                                icon: "alert",
                                text: format!("Your Claude sign-in expires {when}. Sign in again to avoid interruptions."),
                                fixes: vec![Fix::SignIn],
                            });
                        }
                        this.auth = Some(status);
                        this.auth_error = None;
                    }
                    Err(err) => {
                        let e = errors::explain(err.kind(), err.to_string());
                        this.auth_error = Some(e.title.clone());
                        this.set_banner(Banner {
                            key: "auth",
                            bad: true,
                            icon: "alert",
                            text: format!("{}. {}", e.title.trim_end_matches('.'), e.body),
                            fixes: e.fixes,
                        });
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /* ----------------------------------------------------------- sessions */

    fn refresh_sessions(&mut self, cx: &mut Context<Self>) {
        let task = cx.background_spawn(async move { sessions::list_all().unwrap_or_default() });
        cx.spawn(async move |this, cx| {
            let list = task.await;
            this.update(cx, |this, cx| {
                this.sessions = list;
                this.sessions_loaded = true;
                // New or changed chats join a search already on screen.
                if !this.session_filter.read(cx).value().trim().is_empty() {
                    this.search_content(cx);
                }
                if let Some(id) = &this.session.id
                    && let Some(s) = this.sessions.iter().find(|s| &s.id == id)
                {
                    this.session.project = Some(s.project.clone());
                    if this.session.title_source.as_deref() != Some("custom") {
                        this.session.title = Some(s.title.clone());
                        this.session.title_source = Some(s.title_source.to_string());
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn open_session(&mut self, info: SessionInfo, window: &mut Window, cx: &mut Context<Self>) {
        self.resume = None;
        self.resume_attempts = 0;
        if self.running {
            return;
        }
        self.stop_process();
        if !info.cwd.is_empty() {
            self.cwd = PathBuf::from(&info.cwd);
        }
        self.session = OpenSession {
            id: Some(info.id.clone()),
            project: Some(info.project.clone()),
            title: Some(info.title.clone()),
            title_source: Some(info.title_source.to_string()),
            ..Default::default()
        };
        self.conv.clear();
        self.expanded_tools.clear();
        self.popup = None;
        self.menu = None;
        self.find = None;
        self.confirm_delete = None;
        self.status = "Loading chat".into();
        let (project, id) = (info.project.clone(), info.id.clone());
        let task = cx.background_spawn(async move { sessions::load(&project, &id) });
        // Opened from a message search: highlight those words inside the chat.
        let q = self.session_filter.read(cx).value().trim().to_string();
        let find = (self.content_hits.contains_key(&info.id) && !info.title.to_lowercase().contains(&q.to_lowercase())).then_some(q);
        cx.spawn_in(window, async move |this, cx| {
            let entries = task.await;
            this.update_in(cx, |this, window, cx| {
                match entries {
                    Ok(e) => {
                        this.conv.load_history(&e);
                        if !e.is_empty() {
                            this.conv.push(Item::Divider("New messages continue this chat".into()));
                        }
                    }
                    Err(err) => this.conv.add_error(errors::explain(ErrorKind::Unknown, err)),
                }
                this.status.clear();
                this.list.reset(this.conv.items.len());
                this.list.scroll_to_end();
                if let Some(q) = find.clone() {
                    this.toggle_find(window, cx);
                    if let Some(f) = &this.find {
                        f.input.update(cx, |s, cx| s.set_value(q, window, cx));
                    }
                    this.run_find(cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        self.input.update(cx, |s, cx| s.focus(window, cx));
        cx.notify();
    }

    fn new_chat(&mut self, _: &NewChat, window: &mut Window, cx: &mut Context<Self>) {
        self.resume = None;
        self.resume_attempts = 0;
        if self.running {
            return;
        }
        self.stop_process();
        // An old chat runs in its own folder; a new one goes back to the
        // working folder the user picked (or the default one).
        self.cwd = self.settings.cwd.clone().filter(|p| p.is_dir()).unwrap_or_else(platform::home_dir);
        self.session = OpenSession::default();
        self.conv.clear();
        self.expanded_tools.clear();
        self.status.clear();
        self.popup = None;
        self.menu = None;
        self.find = None;
        self.input.update(cx, |s, cx| s.focus(window, cx));
        cx.notify();
    }

    /* ------------------------------------------------------------ process */

    /// Keeps the list's item count in step with the conversation and re-measures
    /// the tail, where streaming text and tool results change heights.
    pub(super) fn sync_list(&mut self) {
        let n = self.conv.items.len();
        let old = self.list.item_count();
        if n > old {
            self.list.splice(old..old, n - old);
        } else if n < old {
            self.list.reset(n);
        }
        let start = old.min(n).saturating_sub(3);
        if start < n {
            self.list.remeasure_items(start..n);
        }
    }

    fn stop_process(&mut self) {
        if let Some(mut p) = self.cli.take() {
            p.kill();
        }
        self.generation += 1;
        self.running = false;
        // The CLI's background shells and agents end with it.
        self.conv.tasks.clear();
    }

    fn ensure_process(&mut self, cx: &mut Context<Self>) -> Result<(), Explained> {
        if self.cli.is_some() {
            return Ok(());
        }
        let opts = StartOptions {
            cwd: self.cwd.clone(),
            resume: self.session.id.clone(),
            permission_mode: self.settings.permission_mode.clone(),
            model: Some(self.settings.model.clone()).filter(|m| m != "default"),
            effort: Some(self.settings.effort.clone()).filter(|e| !e.is_empty()),
        };
        let session = CliSession::start(&opts).map_err(|e| errors::explain(e.kind(), e.to_string()))?;
        self.generation += 1;
        let generation = self.generation;
        let rx = session.events.clone();
        self.cli = Some(session);
        self.stderr_tail.clear();
        cx.spawn(async move |this, cx| {
            while let Ok(ev) = rx.recv().await {
                let alive = this
                    .update(cx, |this, cx| {
                        if this.generation == generation {
                            this.on_cli_event(ev, cx);
                        }
                    })
                    .is_ok();
                if !alive {
                    break;
                }
            }
        })
        .detach();
        Ok(())
    }

    fn send_json(&mut self, msg: &Value) -> Result<(), Explained> {
        let cli = self.cli.as_mut().ok_or_else(|| errors::explain(ErrorKind::ProcessCrashed, "not running"))?;
        cli.send(msg).map_err(|e| errors::explain(e.kind(), e.to_string()))
    }

    fn on_cli_event(&mut self, ev: CliEvent, cx: &mut Context<Self>) {
        match ev {
            CliEvent::Json(v) => {
                for signal in self.conv.apply(&v) {
                    self.on_signal(signal, cx);
                }
            }
            CliEvent::Stderr(line) => {
                self.stderr_tail.push(line);
                if self.stderr_tail.len() > 30 {
                    self.stderr_tail.remove(0);
                }
            }
            CliEvent::Exited => {
                self.cli = None;
                if self.running {
                    let tail = self.stderr_tail.join("\n");
                    let kind = match errors::classify(&tail) {
                        ErrorKind::Unknown => ErrorKind::ProcessCrashed,
                        k => k,
                    };
                    self.conv.add_error(errors::explain(kind, tail));
                    self.running = false;
                    self.status.clear();
                    self.retry = None;
                    // The CLI died mid-turn (often when the connection dropped): continue later too.
                    self.plan_resume(true, cx);
                }
            }
        }
        cx.notify();
    }

    /// Searches what was written in every chat, shortly after typing stops.
    fn search_content(&mut self, cx: &mut Context<Self>) {
        let q = self.session_filter.read(cx).value().trim().to_string();
        self.content_gen += 1;
        let generation = self.content_gen;
        if q.chars().count() < 2 {
            self.content_hits.clear();
            self.content_query.clear();
            return;
        }
        let list = self.sessions.clone();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(250)).await;
            if this.read_with(cx, |this, _| this.content_gen != generation).unwrap_or(true) {
                return;
            }
            let q2 = q.clone();
            let hits = cx.background_spawn(async move { sessions::search(&list, &q2) }).await;
            this.update(cx, |this, cx| {
                if this.content_gen == generation {
                    this.content_hits = hits.into_iter().collect();
                    this.content_query = q;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// A desktop notification, only while the window is in the background.
    fn notify(&self, head: &str, body: String) {
        if self.window_active || self.settings.quiet {
            return;
        }
        let chat = self.session.title.clone().unwrap_or_else(|| "New chat".into());
        crate::notify::show(format!("{head}: {chat}"), body);
    }

    fn on_signal(&mut self, s: Signal, cx: &mut Context<Self>) {
        match s {
            Signal::SessionStarted(id) => self.session.id = Some(id),
            Signal::Status(t) => {
                self.retry = None;
                // Claude at work while Clichat thought it was idle: the CLI started a
                // turn by itself (for instance after a background shell finished).
                if !self.running && self.cli.is_some() {
                    self.begin_cli_turn(cx);
                }
                self.status = t;
            }
            Signal::Delivered(ids) => self.delivered(&ids),
            Signal::Retrying { attempt, max, delay_ms, rate_limited } => {
                self.retry = Some(Retry { until: Instant::now() + Duration::from_millis(delay_ms), attempt, max });
                self.status = if rate_limited { "Rate limited".into() } else { "Connection problem".into() };
            }
            Signal::WaitingForUser => {
                self.status = "Waiting for your answer".into();
                let ask = self.conv.items.iter().rev().find_map(|it| match it {
                    Item::Permission(p) if p.answered.is_none() => Some(p.tool.clone()),
                    _ => None,
                });
                let body = match ask {
                    Some(tool) if !tool.is_empty() => format!("Allow {tool}? Open Clichat to answer."),
                    _ => "Open Clichat to answer.".to_string(),
                };
                self.notify("Claude needs your answer", body);
            }
            Signal::Handshake { models, commands } => {
                self.commands = commands
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(|c| Some((c["name"].as_str()?.to_string(), c["description"].as_str().unwrap_or("").to_string())))
                            .collect()
                    })
                    .unwrap_or_default();
                if self.menu.is_some() {
                    self.update_menu(cx);
                }
                let m = models_from_handshake(&models);
                if !m.is_empty() {
                    self.settings.models = m;
                    self.settings.save();
                }
            }
            Signal::RateLimit(info) => {
                self.usage.apply_rate_limit(&info);
                self.on_rate_limit(&info);
            }
            Signal::TurnEnded { session_id, error } => {
                let (head, body) = if error {
                    let why = self.conv.items.iter().rev().find_map(|it| match it {
                        Item::Error(e) => Some(e.title.clone()),
                        _ => None,
                    });
                    ("Claude stopped", why.unwrap_or_else(|| "Something went wrong. Open Clichat for details.".into()))
                } else {
                    let reply = self.conv.items.iter().rev().find_map(|it| match it {
                        Item::Assistant { text, .. } if !text.trim().is_empty() => {
                            Some(text.trim().lines().next().unwrap_or("").chars().take(140).collect::<String>())
                        }
                        _ => None,
                    });
                    ("Claude finished", reply.unwrap_or_else(|| "The reply is ready.".into()))
                };
                self.notify(head, body);
                if session_id.is_some() {
                    self.session.id = session_id;
                }
                // A message sent with Ctrl+Enter that Claude hasn't read yet: the CLI
                // starts on it right away, so Claude is still working.
                if !self.sent.is_empty() && !self.conv.interrupted {
                    self.status = "Reading your next message".into();
                    self.tool_seen.borrow_mut().clear();
                    self.turn_started = Some(Instant::now());
                    return;
                }
                self.running = false;
                self.status.clear();
                self.tool_seen.borrow_mut().clear();
                if std::mem::take(&mut self.restart_needed) {
                    self.stop_process();
                }
                self.refresh_sessions(cx);
                self.refresh_usage(cx);
                self.maybe_title(cx);
                self.retry = None;
                self.plan_resume(error, cx);
                // Next queued message, unless you stopped Claude or it will continue by itself.
                if !self.conv.interrupted && self.resume.is_none() && !self.queue.is_empty() {
                    let q = self.queue.remove(0);
                    self.dispatch(q, cx);
                }
            }
        }
    }

    fn on_rate_limit(&mut self, info: &Value) {
        let status = info["status"].as_str().unwrap_or("allowed");
        // The fullest limit window decides the message ("five_hour", "seven_day", …).
        let (window_name, used, window_reset) = info["unifiedWindows"]
            .as_object()
            .and_then(|w| {
                w.iter()
                    .filter_map(|(k, v)| Some((k.clone(), v["utilization"].as_f64()?, v["resetsAt"].as_i64())))
                    .max_by(|a, b| a.1.total_cmp(&b.1))
            })
            .unwrap_or_else(|| (String::new(), 0.0, None));
        let reset = window_reset.or(info["resetsAt"].as_i64());
        let when = reset.map(errors::format_reset).unwrap_or_else(|| "later".into());
        let limit = match window_name.as_str() {
            "five_hour" => "5-hour limit",
            "seven_day" => "weekly limit",
            "" => "plan's allowance",
            _ => "usage limit",
        };
        if status == "rejected" {
            self.set_banner(Banner {
                key: "limit",
                bad: true,
                icon: "alert",
                text: format!("You've reached your {limit}. It resets at {when}."),
                fixes: vec![],
            });
        } else if status == "allowed_warning" || used >= 0.9 {
            self.set_banner(Banner {
                key: "limit",
                bad: false,
                icon: "alert",
                text: format!("You've used {:.0}% of your {limit}. It resets at {when}.", used * 100.0),
                fixes: vec![],
            });
        } else {
            self.clear_banner("limit");
        }
    }

    /// One automatic title per new chat, unless the user named it.
    fn maybe_title(&mut self, cx: &mut Context<Self>) {
        let s = &self.session;
        if s.title_requested || s.id.is_none() || matches!(s.title_source.as_deref(), Some("custom") | Some("ai")) {
            return;
        }
        let Some(id) = s.id.clone() else { return };
        self.session.title_requested = true;
        let prompt = self.session.first_prompt.clone();
        let answer = self.conv.first_reply();
        let cwd = self.cwd.display().to_string();
        let task = cx.background_spawn(async move {
            let title = cli::generate_title(&prompt, &answer).ok()?;
            let project = sessions::project_name(&cwd);
            sessions::append_title(&project, &id, &title, false).ok()
        });
        cx.spawn(async move |this, cx| {
            if let Some(title) = task.await {
                this.update(cx, |this, cx| {
                    this.session.title = Some(title);
                    this.session.title_source = Some("ai".into());
                    this.refresh_sessions(cx);
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
    }

    /* -------------------------------------------------------------- send */

    fn on_input(&mut self, _: &Entity<TextareaState>, ev: &InputEvent, window: &mut Window, cx: &mut Context<Self>) {
        match ev {
            InputEvent::PressEnter { shift: false, secondary } => {
                if let Some(ix) = self.menu.as_ref().filter(|m| !m.items.is_empty()).map(|m| m.sel) {
                    self.choose_menu(ix, window, cx);
                } else if *secondary {
                    self.send_now(window, cx);
                } else {
                    self.send(window, cx);
                }
            }
            InputEvent::Change => self.update_menu(cx),
            _ => {}
        }
    }

    /// Takes what is in the message box (text and attachments) as one message.
    fn take_typed(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<(Queued, String)> {
        let text = self.input.read(cx).value().trim().to_string();
        if text.is_empty() && self.attachments.is_empty() {
            return None;
        }
        self.menu = None;
        self.input.update(cx, |s, cx| s.set_value("", window, cx));
        let (full, images, names, image_count) = self.take_attachments(&text);
        let msg = cli::user_message(&full, &images);
        Some((Queued { text, names, image_count, msg }, full))
    }

    /// Enter: sends the message, or queues it while Claude is working.
    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((q, full)) = self.take_typed(window, cx) else { return };
        if self.running {
            self.queue.push(q);
            cx.notify();
            return;
        }
        if self.session.title.is_none() {
            let shown = if q.text.is_empty() { q.names.join(", ") } else { q.text.clone() };
            self.session.title = Some(shown.chars().take(70).collect());
            self.session.first_prompt = full;
        }
        self.dispatch(q, cx);
    }

    /// Ctrl+Enter: while Claude works, the typed message (or else the first
    /// queued one) goes in now, and Claude reads it at its next step, as in
    /// the terminal. When Claude is idle it is the same as Enter.
    fn send_now(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.running {
            if self.input.read(cx).value().trim().is_empty() && self.attachments.is_empty() && !self.queue.is_empty() {
                let q = self.queue.remove(0);
                self.dispatch(q, cx);
            } else {
                self.send(window, cx);
            }
            return;
        }
        let q = match self.take_typed(window, cx) {
            Some((q, _)) => q,
            None if !self.queue.is_empty() => self.queue.remove(0),
            None => return,
        };
        self.inject(q, cx);
    }

    /// Sends a queued message into the running task.
    pub(super) fn send_queued_now(&mut self, ix: usize, cx: &mut Context<Self>) {
        if ix >= self.queue.len() {
            return;
        }
        let q = self.queue.remove(ix);
        if self.running { self.inject(q, cx) } else { self.dispatch(q, cx) }
    }

    pub(super) fn unqueue(&mut self, ix: usize, cx: &mut Context<Self>) {
        if ix < self.queue.len() {
            self.queue.remove(ix);
            cx.notify();
        }
    }

    /// Starts a new turn with a message. Anything you send replaces a planned
    /// automatic continue.
    fn dispatch(&mut self, q: Queued, cx: &mut Context<Self>) {
        self.resume = None;
        self.auto_paused = false;
        self.conv.add_user(&q.text, q.names, q.image_count);
        self.deliver(q.msg, cx);
    }

    /// Hands a message to the running turn: the CLI queues it with priority
    /// "next" and gives it to Claude after the step in progress. It joins the
    /// chat when Claude receives it, so the replies below it are to it.
    fn inject(&mut self, q: Queued, cx: &mut Context<Self>) {
        let id = cli::new_uuid();
        let mut msg = q.msg.clone();
        msg["priority"] = json!("next");
        msg["uuid"] = json!(id);
        match self.send_json(&msg) {
            Ok(()) => self.sent.push((id, q)),
            Err(e) => self.conv.add_error(e),
        }
        self.sync_list();
        cx.notify();
    }

    /// Claude received messages sent with Ctrl+Enter: show them in the chat now.
    fn delivered(&mut self, ids: &[String]) {
        for id in ids {
            if let Some(ix) = self.sent.iter().position(|(s, _)| s == id) {
                let (_, q) = self.sent.remove(ix);
                self.conv.push(Item::User { text: q.text, attachments: q.names, images: q.image_count });
            }
        }
        self.sync_list();
        self.list.scroll_to_end();
    }

    /// Repaints while Claude works (four times a second, for the spinner and
    /// stopwatch) or while an automatic continue counts down (once a second);
    /// stops by itself when neither is happening.
    fn start_ticker(&mut self, cx: &mut Context<Self>) {
        if self.ticking {
            return;
        }
        self.ticking = true;
        cx.spawn(async move |this, cx| {
            let mut wait = 250;
            loop {
                cx.background_executor().timer(Duration::from_millis(wait)).await;
                let next = this
                    .update(cx, |this, cx| {
                        this.tick_resume(cx);
                        if this.running || this.resume.is_some() {
                            cx.notify();
                            Some(if this.running { 250 } else { 1000 })
                        } else {
                            this.ticking = false;
                            None
                        }
                    })
                    .ok()
                    .flatten();
                match next {
                    Some(ms) => wait = ms,
                    None => break,
                }
            }
        })
        .detach();
    }

    /* ---------------------------------------------------- keep going */

    /// A turn the CLI started on its own: show it like any other, with the
    /// status line, stopwatch and Esc to stop.
    fn begin_cli_turn(&mut self, cx: &mut Context<Self>) {
        self.running = true;
        self.resume = None;
        self.conv.begin_turn();
        self.turn_started = Some(Instant::now());
        self.start_ticker(cx);
    }

    /// After a failed turn, plans to continue by itself, as the terminal does:
    /// soon after a connection or server problem (waiting longer each time),
    /// or when a usage limit resets. Stopping Claude yourself plans nothing.
    fn plan_resume(&mut self, error: bool, cx: &mut Context<Self>) {
        // A limit arrives as an error message inside a turn the CLI may still
        // call successful, so the error card counts too.
        let error = error || self.conv.turn_errored;
        if !error {
            self.resume_attempts = 0;
            return;
        }
        if self.conv.interrupted || self.settings.no_auto_continue || self.auto_paused {
            return;
        }
        let kind = self.conv.items.iter().rev().find_map(|it| match it {
            Item::Error(e) => Some(e.kind.clone()),
            _ => None,
        });
        let now = jiff::Timestamp::now().as_second();
        match kind {
            Some(ErrorKind::Offline | ErrorKind::Network | ErrorKind::ServerBusy | ErrorKind::ProcessCrashed) => {
                let attempt = self.resume_attempts + 1;
                if let Some(wait) = RESUME_WAITS.get(attempt as usize - 1) {
                    self.resume_attempts = attempt;
                    self.resume = Some(Resume { at: now + wait, attempt, limit: false });
                }
            }
            Some(ErrorKind::UsageLimit(Some(reset))) => {
                self.resume = Some(Resume { at: reset.max(now) + 30, attempt: 1, limit: true });
            }
            // A limit without a readable reset time: look again every 15 minutes.
            Some(ErrorKind::UsageLimit(None)) => {
                self.resume = Some(Resume { at: now + 15 * 60, attempt: 1, limit: true });
            }
            _ => {}
        }
        if self.resume.is_some() {
            self.start_ticker(cx);
        }
    }

    /// Continues when the planned time has come.
    fn tick_resume(&mut self, cx: &mut Context<Self>) {
        let due = self.resume.as_ref().is_some_and(|r| jiff::Timestamp::now().as_second() >= r.at);
        if due && !self.running {
            self.continue_now(cx);
        }
    }

    /// Sends "continue" to the same chat, like typing it in the terminal.
    pub(super) fn continue_now(&mut self, cx: &mut Context<Self>) {
        let Some(r) = self.resume.take() else { return };
        self.conv.push(Item::Notice(if r.limit {
            "Your usage limit has reset: continuing automatically".into()
        } else {
            "Continuing automatically after the connection problem".into()
        }));
        let msg = cli::user_message("continue", &[]);
        self.dispatch(Queued { text: "continue".into(), names: vec![], image_count: 0, msg }, cx);
    }

    pub(super) fn cancel_resume(&mut self, cx: &mut Context<Self>) {
        self.resume = None;
        self.resume_attempts = 0;
        cx.notify();
    }

    /// Starts the process if needed and sends a user message.
    fn deliver(&mut self, msg: Value, cx: &mut Context<Self>) {
        self.last_send = Some(msg.clone());
        self.running = true;
        self.status = "Working".into();
        self.turn_started = Some(Instant::now());
        self.start_ticker(cx);
        let result = self.ensure_process(cx).and_then(|_| self.send_json(&msg));
        if let Err(e) = result {
            self.conv.add_error(e);
            self.running = false;
            self.status.clear();
            self.cli = None;
        }
        self.sync_list();
        self.list.scroll_to_end();
        cx.notify();
    }

    /// Whether Esc while idle has something to pause: auto-continue is on and
    /// not paused yet, or an automatic continue is counting down.
    pub(super) fn can_pause_auto_continue(&self) -> bool {
        self.resume.is_some() || (!self.settings.no_auto_continue && !self.auto_paused)
    }

    fn stop(&mut self, _: &StopClaude, _: &mut Window, cx: &mut Context<Self>) {
        if !self.running {
            // Esc pauses auto-continue (and cancels a countdown) until you send a message.
            if !self.settings.no_auto_continue {
                self.auto_paused = true;
            }
            if self.resume.is_some() {
                self.cancel_resume(cx);
            }
            cx.notify();
            return;
        }
        self.conv.interrupted = true;
        self.status = "Stopping".into();
        if self.send_json(&cli::interrupt()).is_err() {
            self.stop_process();
            self.status.clear();
        }
        cx.notify();
    }

    fn retry(&mut self, cx: &mut Context<Self>) {
        if let Some(msg) = self.last_send.clone()
            && !self.running
        {
            self.conv.turn_errored = false;
            self.deliver(msg, cx);
        }
    }

    fn run_fix(&mut self, fix: &Fix, window: &mut Window, cx: &mut Context<Self>) {
        match fix {
            Fix::Retry => self.retry(cx),
            Fix::SignIn => match auth::open_login() {
                Ok(()) => self.watch_sign_in(cx),
                Err(e) => self.conv.push(Item::Notice(e)),
            },
            Fix::CheckAgain => self.check_sign_in(cx),
            Fix::NewChat => self.new_chat(&NewChat, window, cx),
            Fix::Compact => self.deliver(cli::user_message("/compact", &[]), cx),
            Fix::UseDefaultModel => {
                self.settings.model = "default".into();
                self.settings.save();
                let _ = self.send_json(&cli::set_model(None));
            }
            Fix::ChooseFolder => self.choose_folder(cx),
            Fix::OpenUrl { url, .. } => cx.open_url(url),
            Fix::Update => self.install_update(cx),
            Fix::RestartToUpdate => self.restart_to_update(cx),
            Fix::ReleaseNotes => {
                if let Some(r) = &self.new_release {
                    cx.open_url(&r.page);
                }
            }
            Fix::SkipUpdate => {
                if let Some(r) = self.new_release.take() {
                    self.settings.skip_version = Some(r.version);
                    self.settings.save();
                }
                self.clear_banner("update");
                cx.notify();
            }
        }
        cx.notify();
    }

    fn choose_folder(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions { files: false, directories: true, multiple: false, prompt: None });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(mut p))) = paths.await
                && let Some(dir) = p.pop()
            {
                this.update(cx, |this, cx| {
                    this.stop_process();
                    this.cwd = dir.clone();
                    this.settings.cwd = Some(dir);
                    this.settings.save();
                    this.session = OpenSession::default();
                    this.conv.clear();
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
    }

    /* -------------------------------------------------------- permissions */

    fn answer_permission(&mut self, request_id: &str, allow: bool, always: bool, cx: &mut Context<Self>) {
        let Some(p) = self.conv.permission_mut(request_id) else { return };
        let response = if allow {
            let upd = if always { p.suggestions.clone() } else { None };
            cli::allow(&p.input, upd.as_ref())
        } else if p.kind == PermissionKind::Plan {
            cli::deny("The user hasn't approved this plan yet. Ask what to change.")
        } else {
            cli::deny("The user denied permission for this tool.")
        };
        let label = match (allow, always) {
            (true, true) => "Allowed for this chat",
            (true, false) => "Allowed",
            (false, _) => "Denied",
        };
        let brief = tool_brief(&p.tool, &p.input);
        p.answered = Some(format!("{label}: {}  {}", p.tool, brief.lines().next().unwrap_or("")));
        if always
            && let Some(mode) = p
                .suggestions
                .as_ref()
                .and_then(|s| s.as_array())
                .and_then(|a| a.iter().find(|x| x["type"] == "setMode"))
                .and_then(|x| x["mode"].as_str())
        {
            self.settings.permission_mode = mode.to_string();
            self.settings.save();
        }
        let msg = cli::permission_response(request_id, response);
        if let Err(e) = self.send_json(&msg) {
            self.conv.add_error(e);
        }
        self.status = "Working".into();
        cx.notify();
    }

    /* ---------------------------------------------------------- toggles */

    fn toggle_sidebar(&mut self, _: &ToggleSidebar, _: &mut Window, cx: &mut Context<Self>) {
        self.settings.sidebar_hidden = !self.settings.sidebar_hidden;
        self.settings.save();
        cx.notify();
    }

    fn toggle_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dark = self.settings.theme != Some(ThemeChoice::Dark);
        self.set_theme(dark, window, cx);
    }

    fn set_theme(&mut self, dark: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.settings.theme = Some(if dark { ThemeChoice::Dark } else { ThemeChoice::Light });
        self.settings.save();
        crate::apply_theme(dark, Some(window), cx);
        cx.notify();
    }

    fn find(&mut self, _: &FindInChat, window: &mut Window, cx: &mut Context<Self>) {
        self.toggle_find(window, cx);
    }
}
