// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 gillandghaz and Clichat contributors

//! The conversation model: turns stream-json events (live or from a saved
//! session) into a list of items to draw. No UI code here, so it's testable.

use crate::errors::{self, Explained};
use serde_json::Value;

#[derive(Clone, Debug)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub input: Value,
    /// (text, is_error) once the tool finished.
    pub result: Option<(String, bool)>,
    /// One-line summaries of what a sub-agent did.
    pub sub: Vec<String>,
    /// Seconds the tool has been running, from the CLI's progress reports.
    pub elapsed: Option<u64>,
}

/// What kind of work a CLI task is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskKind {
    Shell,
    Agent,
    Other,
}

/// Work the CLI runs alongside Claude (a shell, an agent…), from its start
/// until the CLI reports it finished.
#[derive(Clone, Debug)]
pub struct Task {
    pub id: String,
    pub kind: TaskKind,
    pub description: String,
    tool_use_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PermissionKind {
    Tool,
    Plan,
    Question,
}

#[derive(Clone, Debug)]
pub struct Permission {
    pub request_id: String,
    pub kind: PermissionKind,
    pub tool: String,
    pub input: Value,
    pub description: Option<String>,
    pub suggestions: Option<Value>,
    /// Set once answered: the one-line summary shown instead of the card.
    pub answered: Option<String>,
    /// AskUserQuestion answers, keyed by question text.
    pub answers: Vec<(String, String)>,
}

#[derive(Clone, Debug)]
pub enum Item {
    User { text: String, attachments: Vec<String>, images: usize },
    Assistant { msg_id: String, text: String, done: bool },
    Activity(Vec<ToolCall>),
    Permission(Permission),
    Error(Explained),
    Notice(String),
    Divider(String),
    TurnEnd { copy: String, meta: Vec<String> },
}

/// Things the app reacts to beyond redrawing the list.
#[derive(Debug, PartialEq)]
pub enum Signal {
    SessionStarted(String),
    Status(String),
    /// The CLI is retrying a failed request by itself and will try again after `delay_ms`.
    Retrying {
        attempt: u64,
        max: u64,
        delay_ms: u64,
        rate_limited: bool,
    },
    WaitingForUser,
    /// Claude has received these queued user messages (by the uuid they were sent with).
    Delivered(Vec<String>),
    TurnEnded {
        session_id: Option<String>,
        error: bool,
    },
    Handshake {
        commands: Value,
        models: Value,
    },
    RateLimit(Value),
}

#[derive(Default)]
pub struct Conversation {
    pub items: Vec<Item>,
    /// Assistant text blocks of the running turn (joined for "Copy reply").
    turn_texts: Vec<String>,
    current_msg: Option<String>,
    streaming: bool,
    /// An error card was already shown this turn (avoid a duplicate from `result`).
    pub turn_errored: bool,
    pub interrupted: bool,
    /// Output tokens of the running turn's finished messages.
    turn_tokens: u64,
    /// The streaming message: its exact output tokens once the API reports
    /// them; until then, an estimate from what has arrived so far.
    msg_tokens: Option<u64>,
    msg_chars: usize,
    msg_thinking: u64,
    /// Tasks the CLI has started and not yet finished.
    pub tasks: Vec<Task>,
}

/// 1234 → "1.2k", like the terminal's token counter.
pub fn short_count(n: u64) -> String {
    match n {
        0..=999 => n.to_string(),
        1_000..=999_999 => format!("{:.1}k", n as f64 / 1_000.0),
        _ => format!("{:.1}M", n as f64 / 1_000_000.0),
    }
}

/// One-line description of a tool call, for its row.
pub fn tool_brief(name: &str, input: &Value) -> String {
    let s = |k: &str| input[k].as_str().unwrap_or("").to_string();
    match name {
        "Bash" | "PowerShell" => s("command"),
        "Read" | "Write" | "Edit" | "MultiEdit" => s("file_path"),
        "NotebookEdit" => s("notebook_path"),
        "Grep" => {
            let p = s("path");
            if p.is_empty() { s("pattern") } else { format!("{}  in {}", s("pattern"), p) }
        }
        "Glob" => s("pattern"),
        "WebFetch" => s("url"),
        "WebSearch" => s("query"),
        "Task" | "Agent" => s("description"),
        "TodoWrite" => format!("{} tasks", input["todos"].as_array().map_or(0, |a| a.len())),
        "Skill" => s("skill"),
        _ => input.as_object().and_then(|o| o.values().find_map(|v| v.as_str().map(String::from))).unwrap_or_default(),
    }
}

/// Icon for a tool row.
pub fn tool_icon(name: &str) -> &'static str {
    match name {
        "Bash" | "PowerShell" => "terminal",
        "Read" => "file",
        "Write" | "Edit" | "MultiEdit" | "NotebookEdit" => "file-edit",
        "Grep" | "Glob" => "search",
        "WebFetch" | "WebSearch" => "globe",
        "Task" | "Agent" => "bot",
        "TodoWrite" => "list",
        "ExitPlanMode" => "plan",
        "AskUserQuestion" => "help",
        _ => "wrench",
    }
}

pub fn result_text(content: &Value) -> String {
    match content {
        Value::String(s) => s.clone(),
        Value::Array(a) => a
            .iter()
            .map(|c| match c["type"].as_str() {
                Some("text") => c["text"].as_str().unwrap_or("").to_string(),
                Some("image") => "[image]".into(),
                Some(t) => format!("[{t}]"),
                None => String::new(),
            })
            .collect::<Vec<_>>()
            .join("\n"),
        other => other.to_string(),
    }
}

/// Text of an API error the CLI reports as an assistant message, if this is one.
fn api_error_text(event: &Value) -> Option<String> {
    let blocks = event["message"]["content"].as_array()?;
    let text: String = blocks.iter().filter(|b| b["type"] == "text").filter_map(|b| b["text"].as_str()).collect::<Vec<_>>().join("\n");
    let flagged = event.get("error").is_some_and(|e| !e.is_null())
        || event["message"]["isApiErrorMessage"].as_bool() == Some(true)
        || event["isApiErrorMessage"].as_bool() == Some(true);
    let looks = {
        let t = text.trim_start();
        t.starts_with("API Error")
            || t.starts_with("Invalid API key")
            || t.starts_with("Credit balance is too low")
            || t.starts_with("Claude AI usage limit reached")
            || t.starts_with("You've hit your")
            || t.contains("Please run /login")
    };
    (flagged || looks).then(|| if text.is_empty() { event["error"].to_string() } else { text })
}

impl Conversation {
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn push(&mut self, item: Item) {
        self.items.push(item);
    }

    /// Starts counting a new turn: yours, or one the CLI starts by itself
    /// (for instance when a background task finishes).
    pub fn begin_turn(&mut self) {
        self.turn_errored = false;
        self.interrupted = false;
        self.turn_tokens = 0;
        self.msg_tokens = None;
        self.msg_chars = 0;
        self.msg_thinking = 0;
    }

    pub fn add_user(&mut self, text: &str, attachments: Vec<String>, images: usize) {
        self.begin_turn();
        self.items.push(Item::User { text: text.to_string(), attachments, images });
    }

    /// Output tokens of the running turn so far, the way the terminal counts
    /// them: exact for finished messages, estimated for the one streaming
    /// (about 4 characters per token, plus the CLI's thinking estimate).
    pub fn output_tokens(&self) -> u64 {
        self.turn_tokens + self.msg_tokens.unwrap_or((self.msg_chars / 4) as u64 + self.msg_thinking)
    }

    /// Tasks running in the background: everything except the tool call
    /// Claude is waiting on right now, which its own row already shows.
    pub fn background_tasks(&self) -> Vec<&Task> {
        self.tasks
            .iter()
            .filter(|t| {
                let waiting = t.tool_use_id.as_deref().and_then(|id| self.tool(id)).is_some_and(|c| c.result.is_none());
                !waiting
            })
            .collect()
    }

    /// "2 shells", "1 agent", "2 shells and 1 agent", or None.
    pub fn background_summary(&self) -> Option<String> {
        let bg = self.background_tasks();
        let count = |k: TaskKind| bg.iter().filter(|t| t.kind == k).count();
        let part = |n: usize, one: &str, many: &str| (n > 0).then(|| format!("{n} {}", if n == 1 { one } else { many }));
        let parts: Vec<String> = [
            part(count(TaskKind::Shell), "shell", "shells"),
            part(count(TaskKind::Agent), "agent", "agents"),
            part(count(TaskKind::Other), "task", "tasks"),
        ]
        .into_iter()
        .flatten()
        .collect();
        (!parts.is_empty()).then(|| parts.join(" and "))
    }

    fn tool(&self, id: &str) -> Option<&ToolCall> {
        self.items.iter().rev().find_map(|it| match it {
            Item::Activity(tools) => tools.iter().find(|t| t.id == id),
            _ => None,
        })
    }

    /// Closes the streaming message's count before the next one starts.
    fn next_message(&mut self) {
        self.turn_tokens = self.output_tokens();
        self.msg_tokens = None;
        self.msg_chars = 0;
        self.msg_thinking = 0;
    }

    pub fn add_error(&mut self, e: Explained) {
        self.turn_errored = true;
        self.items.push(Item::Error(e));
    }

    fn tool_mut(&mut self, id: &str) -> Option<&mut ToolCall> {
        self.items.iter_mut().rev().find_map(|it| match it {
            Item::Activity(tools) => tools.iter_mut().find(|t| t.id == id),
            _ => None,
        })
    }

    fn add_tool(&mut self, call: ToolCall) {
        if let Some(t) = self.tool_mut(&call.id) {
            if t.input.is_null() {
                t.input = call.input;
            }
            return;
        }
        if let Some(Item::Activity(tools)) = self.items.last_mut() {
            tools.push(call);
        } else {
            self.items.push(Item::Activity(vec![call]));
        }
    }

    /// Finalises (or creates) the text bubble of message `msg_id`.
    fn set_text(&mut self, msg_id: &str, text: &str, done: bool) {
        let open = self.items.iter_mut().rev().find_map(|it| match it {
            Item::Assistant { msg_id: m, text: t, done: d } if m == msg_id && !*d => Some((t, d)),
            _ => None,
        });
        match open {
            Some((t, d)) => {
                *t = text.to_string();
                *d = done;
            }
            None => self.items.push(Item::Assistant { msg_id: msg_id.to_string(), text: text.to_string(), done }),
        }
        if done {
            self.turn_texts.push(text.to_string());
        }
    }

    /// Closes the running turn with a copy button and stats.
    pub fn end_turn(&mut self, meta: Vec<String>) {
        let copy = std::mem::take(&mut self.turn_texts).join("\n\n");
        for it in &mut self.items {
            if let Item::Assistant { done, .. } = it {
                *done = true;
            }
        }
        self.streaming = false;
        if !copy.is_empty() || !meta.is_empty() {
            self.items.push(Item::TurnEnd { copy, meta });
        }
    }

    fn assistant_message(&mut self, msg: &Value, parent: Option<&str>) {
        let msg_id = msg["id"].as_str().unwrap_or("").to_string();
        for b in msg["content"].as_array().into_iter().flatten() {
            if let Some(parent) = parent {
                let line = match b["type"].as_str() {
                    Some("tool_use") => {
                        let name = b["name"].as_str().unwrap_or("");
                        format!("{name}  {}", tool_brief(name, &b["input"]))
                    }
                    Some("text") => b["text"].as_str().unwrap_or("").trim().to_string(),
                    _ => continue,
                };
                if !line.is_empty()
                    && let Some(t) = self.tool_mut(parent)
                {
                    t.sub.push(line.lines().next().unwrap_or("").chars().take(160).collect());
                }
                continue;
            }
            match b["type"].as_str() {
                Some("text") => {
                    let text = b["text"].as_str().unwrap_or("");
                    if !text.is_empty() {
                        self.set_text(&msg_id, text, true);
                    }
                }
                Some("tool_use") => self.add_tool(ToolCall {
                    id: b["id"].as_str().unwrap_or("").to_string(),
                    name: b["name"].as_str().unwrap_or("").to_string(),
                    input: b["input"].clone(),
                    result: None,
                    sub: vec![],
                    elapsed: None,
                }),
                _ => {}
            }
        }
    }

    fn user_content(&mut self, content: &Value, live: bool) {
        match content {
            Value::String(s) => {
                if !live {
                    self.user_text(s, 0);
                }
            }
            Value::Array(blocks) => {
                let mut texts = vec![];
                let mut images = 0;
                for b in blocks {
                    match b["type"].as_str() {
                        Some("tool_result") => {
                            let id = b["tool_use_id"].as_str().unwrap_or("");
                            let text = result_text(&b["content"]);
                            let is_err = b["is_error"].as_bool().unwrap_or(false);
                            if let Some(t) = self.tool_mut(id) {
                                t.result = Some((text, is_err));
                            }
                        }
                        Some("text") => texts.push(b["text"].as_str().unwrap_or("").to_string()),
                        Some("image") => images += 1,
                        _ => {}
                    }
                }
                if !live && (!texts.is_empty() || images > 0) {
                    self.user_text(&texts.join("\n"), images);
                }
            }
            _ => {}
        }
    }

    fn user_text(&mut self, text: &str, images: usize) {
        let t = text.trim();
        if t.starts_with("[Request interrupted") {
            self.items.push(Item::Notice("Stopped by you".into()));
            return;
        }
        // A new prompt in history closes the previous reply.
        if !self.turn_texts.is_empty() && !t.is_empty() {
            self.end_turn(vec![]);
        }
        if t.starts_with('<') {
            // A slash command saved in history: <command-name>/model</command-name>…
            let tag = |name: &str| {
                let open = format!("<{name}>");
                let close = format!("</{name}>");
                let start = t.find(&open)? + open.len();
                let end = t[start..].find(&close)? + start;
                Some(t[start..end].to_string())
            };
            if let Some(cmd) = tag("command-name") {
                let args = tag("command-args").unwrap_or_default();
                self.items.push(Item::User { text: format!("{cmd} {args}").trim().to_string(), attachments: vec![], images: 0 });
            }
            return;
        }
        if t.is_empty() && images == 0 {
            return;
        }
        self.items.push(Item::User { text: t.to_string(), attachments: vec![], images });
    }

    /// Rebuilds the list from a saved session (`sessions::load` entries).
    pub fn load_history(&mut self, entries: &[Value]) {
        self.clear();
        for e in entries {
            if e["isMeta"].as_bool() == Some(true) {
                continue;
            }
            match e["type"].as_str() {
                Some("assistant") => self.assistant_message(&e["message"], None),
                Some("user") => self.user_content(&e["message"]["content"], false),
                _ => {}
            }
        }
        if !self.turn_texts.is_empty() {
            self.end_turn(vec![]);
        }
        // Tools that never got a result (an interrupted session) are shown as finished.
        for it in &mut self.items {
            if let Item::Activity(tools) = it {
                for t in tools.iter_mut().filter(|t| t.result.is_none()) {
                    t.result = Some((String::new(), false));
                }
            }
        }
    }

    /// Applies one live stream-json event. Returns what the app should react to.
    pub fn apply(&mut self, ev: &Value) -> Vec<Signal> {
        let mut out = vec![];
        let parent = ev["parent_tool_use_id"].as_str();
        match ev["type"].as_str() {
            Some("system") => match ev["subtype"].as_str() {
                Some("init") => {
                    if let Some(id) = ev["session_id"].as_str() {
                        out.push(Signal::SessionStarted(id.to_string()));
                    }
                }
                Some("compact_boundary") => self.items.push(Item::Divider("Older messages were summarised".into())),
                Some("status") if ev["status"] == "compacting" => out.push(Signal::Status("Summarising the chat".into())),
                Some("status") if ev["status"] == "requesting" => {
                    out.push(Signal::Status("Waiting for Claude".into()));
                    // A request that carries messages sent while Claude worked: they reach Claude now.
                    let ids: Vec<String> =
                        ev["user_message_uuids"].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(String::from)).collect();
                    if !ids.is_empty() {
                        out.push(Signal::Delivered(ids));
                    }
                }
                Some("task_started") => {
                    if let Some(id) = ev["task_id"].as_str()
                        && !self.tasks.iter().any(|t| t.id == id)
                    {
                        let kind = match ev["task_type"].as_str().unwrap_or("") {
                            "local_bash" => TaskKind::Shell,
                            t if t.ends_with("agent") || t == "in_process_teammate" => TaskKind::Agent,
                            _ => TaskKind::Other,
                        };
                        self.tasks.push(Task {
                            id: id.to_string(),
                            kind,
                            description: ev["description"].as_str().unwrap_or("").to_string(),
                            tool_use_id: ev["tool_use_id"].as_str().map(String::from),
                        });
                    }
                }
                Some("task_notification") => {
                    let status = ev["status"].as_str().unwrap_or("");
                    let done = matches!(status, "completed" | "failed" | "killed" | "stopped" | "cancelled");
                    if done && let Some(id) = ev["task_id"].as_str() {
                        // Work left in the background gets a note when it ends, as in the terminal.
                        let background = self.background_tasks().iter().find(|t| t.id == id).map(|t| (t.kind, t.description.clone()));
                        if let Some((kind, description)) = background {
                            let what = match kind {
                                TaskKind::Shell => "Background shell",
                                TaskKind::Agent => "Background agent",
                                TaskKind::Other => "Background task",
                            };
                            let how = match status {
                                "completed" => "finished",
                                "failed" => "failed",
                                _ => "stopped",
                            };
                            let name = if description.is_empty() { ev["summary"].as_str().unwrap_or("").to_string() } else { description };
                            self.items.push(Item::Notice(if name.is_empty() {
                                format!("{what} {how}")
                            } else {
                                format!("{what} {how}: {name}")
                            }));
                        }
                        self.tasks.retain(|t| t.id != id);
                    }
                }
                Some("thinking_tokens") if parent.is_none() => {
                    if let Some(n) = ev["estimated_tokens"].as_u64() {
                        self.msg_thinking = n;
                    }
                }
                Some("api_retry") => out.push(Signal::Retrying {
                    attempt: ev["attempt"].as_u64().unwrap_or(1),
                    max: ev["max_retries"].as_u64().unwrap_or(0),
                    delay_ms: ev["retry_delay_ms"].as_u64().unwrap_or(0),
                    rate_limited: ev["error"] == "rate_limit" || ev["error_status"] == 429,
                }),
                _ => {}
            },
            Some("stream_event") if parent.is_none() => {
                let e = &ev["event"];
                match e["type"].as_str() {
                    Some("message_start") => {
                        self.next_message();
                        self.current_msg = e["message"]["id"].as_str().map(String::from);
                    }
                    Some("message_delta") => {
                        if let Some(n) = e["usage"]["output_tokens"].as_u64() {
                            self.msg_tokens = Some(n);
                        }
                    }
                    Some("content_block_start") => match e["content_block"]["type"].as_str() {
                        Some("text") => {
                            let id = self.current_msg.clone().unwrap_or_default();
                            self.items.push(Item::Assistant { msg_id: id, text: String::new(), done: false });
                            self.streaming = true;
                            out.push(Signal::Status("Writing".into()));
                        }
                        Some("thinking" | "redacted_thinking") => out.push(Signal::Status("Thinking".into())),
                        Some("tool_use") => {
                            let b = &e["content_block"];
                            let name = b["name"].as_str().unwrap_or("a tool");
                            // The row appears now; its input arrives with the finished message.
                            if let Some(id) = b["id"].as_str() {
                                self.add_tool(ToolCall {
                                    id: id.to_string(),
                                    name: name.to_string(),
                                    input: Value::Null,
                                    result: None,
                                    sub: vec![],
                                    elapsed: None,
                                });
                            }
                            out.push(Signal::Status(format!("Preparing {name}")))
                        }
                        _ => {}
                    },
                    Some("content_block_delta") => {
                        let d = &e["delta"];
                        // Text and tool input both count towards the token estimate.
                        let piece = d["text"].as_str().or(d["partial_json"].as_str()).unwrap_or("");
                        self.msg_chars += piece.len();
                        if d["type"] == "text_delta"
                            && let Some(Item::Assistant { text, done: false, .. }) =
                                self.items.iter_mut().rev().find(|i| matches!(i, Item::Assistant { done: false, .. }))
                        {
                            text.push_str(piece);
                        }
                    }
                    _ => {}
                }
            }
            Some("assistant") => {
                if parent.is_none()
                    && let Some(raw) = api_error_text(ev)
                {
                    // Drop the half-streamed bubble that carried the error text.
                    if let Some(pos) = self.items.iter().rposition(|i| matches!(i, Item::Assistant { done: false, .. })) {
                        self.items.remove(pos);
                    }
                    self.add_error(errors::explain(errors::classify(&raw), raw));
                    return out;
                }
                self.assistant_message(&ev["message"], parent);
                if let Some(t) = ev["message"]["content"].as_array().and_then(|c| c.iter().rev().find(|b| b["type"] == "tool_use")) {
                    let name = t["name"].as_str().unwrap_or("a tool");
                    let brief: String = tool_brief(name, &t["input"]).lines().next().unwrap_or("").chars().take(60).collect();
                    let doing = if brief.is_empty() { format!("Running {name}") } else { format!("Running {name} · {brief}") };
                    out.push(Signal::Status(if parent.is_some() { format!("Agent: {doing}") } else { doing }));
                }
            }
            Some("tool_progress") => {
                if let (Some(id), Some(secs)) = (ev["tool_use_id"].as_str(), ev["elapsed_time_seconds"].as_u64())
                    && let Some(t) = self.tool_mut(id)
                {
                    t.elapsed = Some(secs);
                }
            }
            Some("user") if parent.is_none() => {
                if ev["message"]["content"].as_array().is_some_and(|c| c.iter().any(|b| b["type"] == "tool_result")) {
                    out.push(Signal::Status("Reading the results".into()));
                }
                self.user_content(&ev["message"]["content"], true)
            }
            Some("control_request") if ev["request"]["subtype"] == "can_use_tool" => {
                let r = &ev["request"];
                let tool = r["tool_name"].as_str().unwrap_or("").to_string();
                let kind = match tool.as_str() {
                    "ExitPlanMode" => PermissionKind::Plan,
                    "AskUserQuestion" => PermissionKind::Question,
                    _ => PermissionKind::Tool,
                };
                self.items.push(Item::Permission(Permission {
                    request_id: ev["request_id"].as_str().unwrap_or("").to_string(),
                    kind,
                    tool: r["display_name"].as_str().unwrap_or(&tool).to_string(),
                    input: r["input"].clone(),
                    description: r["description"].as_str().or(r["title"].as_str()).map(String::from),
                    suggestions: r.get("permission_suggestions").filter(|v| v.as_array().is_some_and(|a| !a.is_empty())).cloned(),
                    answered: None,
                    answers: vec![],
                }));
                out.push(Signal::WaitingForUser);
            }
            Some("control_response") => {
                let r = &ev["response"]["response"];
                if r.get("commands").is_some() || r.get("models").is_some() {
                    out.push(Signal::Handshake { commands: r["commands"].clone(), models: r["models"].clone() });
                }
            }
            Some("rate_limit_event") => out.push(Signal::RateLimit(ev["rate_limit_info"].clone())),
            Some("result") => {
                let failed = ev["is_error"].as_bool() == Some(true) || ev["subtype"].as_str().is_some_and(|s| s != "success");
                let mut meta = vec![];
                if let Some(ms) = ev["duration_ms"].as_f64() {
                    meta.push(format!("{:.1} s", ms / 1000.0));
                }
                if let Some(n) = ev["num_turns"].as_u64() {
                    meta.push(format!("{n} {}", if n == 1 { "step" } else { "steps" }));
                }
                if let Some(n) = ev["usage"]["output_tokens"].as_u64().filter(|&n| n > 0) {
                    meta.push(format!("{} tokens", short_count(n)));
                }
                if let Some(c) = ev["total_cost_usd"].as_f64() {
                    meta.push(format!("${c:.3}"));
                }
                if self.interrupted {
                    self.items.push(Item::Notice("Stopped by you".into()));
                } else if failed && !self.turn_errored {
                    let raw = ev["result"]
                        .as_str()
                        .map(String::from)
                        .or_else(|| ev["errors"].as_array().map(|a| a.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>().join("\n")))
                        .unwrap_or_else(|| ev["subtype"].as_str().unwrap_or("error").to_string());
                    self.add_error(errors::explain(errors::classify(&raw), raw));
                }
                self.end_turn(meta);
                out.push(Signal::TurnEnded { session_id: ev["session_id"].as_str().map(String::from), error: failed });
            }
            _ => {}
        }
        out
    }

    /// Text of the last assistant reply (for automatic titles).
    pub fn first_reply(&self) -> String {
        self.items
            .iter()
            .find_map(|i| match i {
                Item::Assistant { text, .. } => Some(text.clone()),
                _ => None,
            })
            .unwrap_or_default()
    }

    pub fn permission_mut(&mut self, request_id: &str) -> Option<&mut Permission> {
        self.items.iter_mut().rev().find_map(|i| match i {
            Item::Permission(p) if p.request_id == request_id => Some(p),
            _ => None,
        })
    }

    pub fn is_streaming(&self) -> bool {
        self.streaming
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn streams_text_then_finalises() {
        let mut c = Conversation::default();
        c.apply(&json!({"type":"stream_event","event":{"type":"message_start","message":{"id":"m1"}}}));
        c.apply(&json!({"type":"stream_event","event":{"type":"content_block_start","content_block":{"type":"text"}}}));
        c.apply(&json!({"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"po"}}}));
        c.apply(&json!({"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"ng"}}}));
        c.apply(&json!({"type":"assistant","message":{"id":"m1","content":[{"type":"text","text":"pong"}]}}));
        let s = c.apply(&json!({"type":"result","subtype":"success","duration_ms":1500,"num_turns":1,"session_id":"s"}));
        assert!(matches!(&c.items[0], Item::Assistant { text, done: true, .. } if text == "pong"));
        assert!(matches!(&c.items[1], Item::TurnEnd { copy, .. } if copy == "pong"));
        assert_eq!(s, vec![Signal::TurnEnded { session_id: Some("s".into()), error: false }]);
    }

    #[test]
    fn tools_group_and_get_results() {
        let mut c = Conversation::default();
        c.apply(&json!({"type":"assistant","message":{"id":"m","content":[
            {"type":"tool_use","id":"t1","name":"Read","input":{"file_path":"a.rs"}},
            {"type":"tool_use","id":"t2","name":"Bash","input":{"command":"ls"}}]}}));
        c.apply(&json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"t2","content":"x","is_error":true}]}}));
        let Item::Activity(tools) = &c.items[0] else { panic!() };
        assert_eq!(tools.len(), 2);
        assert_eq!(tools[1].result, Some(("x".into(), true)));
    }

    #[test]
    fn api_errors_become_error_cards_once() {
        let mut c = Conversation::default();
        c.apply(&json!({"type":"assistant","message":{"id":"m","content":[{"type":"text","text":"Invalid API key · Please run /login"}]}}));
        c.apply(&json!({"type":"result","subtype":"success","is_error":true,"result":"Invalid API key · Please run /login"}));
        let errors: Vec<_> = c.items.iter().filter(|i| matches!(i, Item::Error(_))).collect();
        assert_eq!(errors.len(), 1);
        let Item::Error(e) = errors[0] else { panic!() };
        assert_eq!(e.kind, errors::ErrorKind::SignedOut);
    }

    #[test]
    fn history_splits_turns_and_reads_commands() {
        let mut c = Conversation::default();
        c.load_history(&[
            json!({"type":"user","message":{"content":"hello"}}),
            json!({"type":"assistant","message":{"id":"a","content":[{"type":"text","text":"hi"}]}}),
            json!({"type":"user","message":{"content":"<command-name>/model</command-name><command-args>opus</command-args>"}}),
            json!({"type":"user","message":{"content":"next"}}),
        ]);
        let kinds: Vec<_> = c
            .items
            .iter()
            .map(|i| match i {
                Item::User { text, .. } => format!("U:{text}"),
                Item::Assistant { .. } => "A".into(),
                Item::TurnEnd { .. } => "E".into(),
                _ => "?".into(),
            })
            .collect();
        assert_eq!(kinds, ["U:hello", "A", "E", "U:/model opus", "U:next"]);
    }

    #[test]
    fn counts_output_tokens_live_then_exactly() {
        let mut c = Conversation::default();
        c.add_user("hi", vec![], 0);
        c.apply(&json!({"type":"stream_event","event":{"type":"message_start","message":{"id":"m1"}}}));
        c.apply(&json!({"type":"stream_event","event":{"type":"content_block_start","content_block":{"type":"text"}}}));
        c.apply(&json!({"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"abcdefgh"}}}));
        assert_eq!(c.output_tokens(), 2, "8 characters ≈ 2 tokens while streaming");
        c.apply(&json!({"type":"stream_event","event":{"type":"message_delta","usage":{"output_tokens":5}}}));
        assert_eq!(c.output_tokens(), 5, "the API's count replaces the estimate");
        c.apply(&json!({"type":"stream_event","event":{"type":"message_start","message":{"id":"m2"}}}));
        c.apply(&json!({"type":"system","subtype":"thinking_tokens","estimated_tokens":40}));
        assert_eq!(c.output_tokens(), 45, "finished messages add up");
        c.add_user("again", vec![], 0);
        assert_eq!(c.output_tokens(), 0, "a new turn starts from zero");
        assert_eq!(short_count(1234), "1.2k");
    }

    #[test]
    fn tool_row_appears_when_the_call_starts() {
        let mut c = Conversation::default();
        c.apply(&json!({"type":"stream_event","event":{"type":"content_block_start","content_block":{"type":"tool_use","id":"t1","name":"Bash"}}}));
        let rows = |c: &Conversation| match c.items.last() {
            Some(Item::Activity(t)) => t.clone(),
            _ => vec![],
        };
        assert_eq!(rows(&c).len(), 1);
        assert!(rows(&c)[0].input.is_null());
        let s = c.apply(&json!({"type":"assistant","message":{"id":"m","content":[{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"cargo test"}}]}}));
        assert_eq!(rows(&c).len(), 1, "the finished message fills the same row");
        assert_eq!(rows(&c)[0].input["command"], "cargo test");
        assert_eq!(s, vec![Signal::Status("Running Bash · cargo test".into())]);
        c.apply(&json!({"type":"tool_progress","tool_use_id":"t1","tool_name":"Bash","elapsed_time_seconds":7}));
        assert_eq!(rows(&c)[0].elapsed, Some(7));
    }

    #[test]
    fn counts_background_tasks_until_they_finish() {
        let mut c = Conversation::default();
        // A shell Claude waits on (its row has no result yet) isn't "background".
        c.apply(&json!({"type":"assistant","message":{"id":"m","content":[{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"sleep 9"}}]}}));
        c.apply(&json!({"type":"system","subtype":"task_started","task_id":"a","tool_use_id":"t1","task_type":"local_bash","description":"Sleep"}));
        assert_eq!(c.background_summary(), None);
        // Two shells left running in the background, and an agent.
        c.apply(&json!({"type":"system","subtype":"task_started","task_id":"b","tool_use_id":"t2","task_type":"local_bash","description":"Dev server"}));
        c.apply(&json!({"type":"system","subtype":"task_started","task_id":"c","task_type":"local_bash","description":"Watcher"}));
        c.apply(&json!({"type":"system","subtype":"task_started","task_id":"d","task_type":"local_agent","description":"Review"}));
        assert_eq!(c.background_summary().as_deref(), Some("2 shells and 1 agent"));
        c.apply(&json!({"type":"system","subtype":"task_notification","task_id":"c","status":"completed"}));
        c.apply(&json!({"type":"system","subtype":"task_notification","task_id":"d","status":"killed"}));
        assert_eq!(c.background_summary().as_deref(), Some("1 shell"));
        let notes: Vec<_> = c
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Notice(n) => Some(n.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(notes, ["Background shell finished: Watcher", "Background agent stopped: Review"]);
    }

    #[test]
    fn reports_when_a_queued_message_reaches_claude() {
        let mut c = Conversation::default();
        let s = c.apply(&json!({"type":"system","subtype":"status","status":"requesting","user_message_uuids":["u-1"]}));
        assert_eq!(s, vec![Signal::Status("Waiting for Claude".into()), Signal::Delivered(vec!["u-1".into()])]);
        let s = c.apply(&json!({"type":"system","subtype":"status","status":"requesting"}));
        assert_eq!(s, vec![Signal::Status("Waiting for Claude".into())]);
        let id = crate::cli::new_uuid();
        // Checked without printing the values: CodeQL treats a logged UUID as sensitive.
        assert!(id.len() == 36 && &id[14..15] == "4", "not a version-4 UUID");
        assert!(id != crate::cli::new_uuid(), "two UUIDs came out equal");
    }

    #[test]
    fn permission_request_waits_for_user() {
        let mut c = Conversation::default();
        let s = c.apply(&json!({"type":"control_request","request_id":"r1","request":{"subtype":"can_use_tool","tool_name":"Write","input":{"file_path":"x"}}}));
        assert_eq!(s, vec![Signal::WaitingForUser]);
        assert!(c.permission_mut("r1").is_some());
    }
}
