// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 gillandghaz and Clichat contributors

//! The `claude` CLI process.
//!
//! The app runs `claude -p` in stream-json mode: every line it prints is one
//! JSON event (text deltas, tool calls, permission requests, results), and
//! every line we write to stdin is one message (user prompts, permission
//! answers, interrupts). Reader threads forward events over an async channel
//! so the UI can await them without blocking.

use crate::errors::CoreError;
use crate::platform::{claude_bin, hidden_command};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Stdio};
use std::time::{Duration, Instant};

/// Effort levels the CLI accepts for `--effort`.
pub const EFFORTS: &[&str] = &["low", "medium", "high", "xhigh", "max"];

/// How to start a session.
#[derive(Clone, Debug, Default)]
pub struct StartOptions {
    pub cwd: PathBuf,
    /// Session ID to continue (`--resume`).
    pub resume: Option<String>,
    /// `default`, `acceptEdits`, `plan` or `bypassPermissions`.
    pub permission_mode: String,
    /// Model alias or ID; `None` uses the CLI default.
    pub model: Option<String>,
    /// `low`, `medium`, `high`, `xhigh` or `max`; `None` lets the model decide.
    pub effort: Option<String>,
}

/// One thing the CLI process did.
#[derive(Debug)]
pub enum CliEvent {
    /// A stream-json event line.
    Json(Value),
    /// A line on stderr (kept for diagnosing crashes).
    Stderr(String),
    /// stdout closed: the process ended.
    Exited,
}

/// A running `claude` process. Dropping it kills the process.
pub struct CliSession {
    child: Child,
    stdin: ChildStdin,
    pub events: async_channel::Receiver<CliEvent>,
}

impl CliSession {
    pub fn start(opts: &StartOptions) -> Result<Self, CoreError> {
        if !opts.cwd.is_dir() {
            return Err(CoreError::FolderMissing(opts.cwd.display().to_string()));
        }
        let mut cmd = hidden_command(claude_bin());
        cmd.args([
            "-p",
            "--input-format",
            "stream-json",
            "--output-format",
            "stream-json",
            "--verbose",
            "--include-partial-messages",
            // Permission prompts come to us on stdout as control_request messages.
            "--permission-prompt-tool",
            "stdio",
        ]);
        if !opts.permission_mode.is_empty() {
            cmd.args(["--permission-mode", &opts.permission_mode]);
        }
        if let Some(model) = opts.model.as_deref().filter(|m| !m.is_empty()) {
            cmd.args(["--model", model]);
        }
        if let Some(effort) = opts.effort.as_deref().filter(|e| EFFORTS.contains(e)) {
            cmd.args(["--effort", effort]);
        }
        if let Some(id) = opts.resume.as_deref().filter(|s| crate::sessions::valid_id(s)) {
            cmd.args(["--resume", id]);
        }
        cmd.current_dir(&opts.cwd).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());

        let mut child = cmd.spawn().map_err(CoreError::from_spawn)?;
        let stdout = child.stdout.take().expect("piped stdout");
        let stderr = child.stderr.take().expect("piped stderr");
        let stdin = child.stdin.take().expect("piped stdin");
        let (tx, events) = async_channel::unbounded();

        let tx_out = tx.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if line.trim().is_empty() {
                    continue;
                }
                if let Ok(v) = serde_json::from_str::<Value>(&line)
                    && tx_out.send_blocking(CliEvent::Json(v)).is_err()
                {
                    return;
                }
            }
            let _ = tx_out.send_blocking(CliEvent::Exited);
        });
        std::thread::spawn(move || {
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                if tx.send_blocking(CliEvent::Stderr(line)).is_err() {
                    return;
                }
            }
        });

        let mut session = Self { child, stdin, events };
        // Handshake, the same way the Agent SDK does it: the answer lists the
        // available slash commands and models.
        session.send(&json!({
            "type": "control_request",
            "request_id": "init",
            "request": { "subtype": "initialize" }
        }))?;
        Ok(session)
    }

    /// Writes one JSON message to the CLI's stdin.
    pub fn send(&mut self, msg: &Value) -> Result<(), CoreError> {
        let mut line = msg.to_string();
        line.push('\n');
        self.stdin.write_all(line.as_bytes()).and_then(|_| self.stdin.flush()).map_err(|e| CoreError::ProcessGone(e.to_string()))
    }

    pub fn kill(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for CliSession {
    fn drop(&mut self) {
        self.kill();
    }
}

/* ------------------------------------------------------- outgoing messages */

fn request_id() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(1);
    format!("req-{}", N.fetch_add(1, Ordering::Relaxed))
}

/// A user message; `images` are (media type, base64 data) pairs.
pub fn user_message(text: &str, images: &[(String, String)]) -> Value {
    let content = if images.is_empty() {
        json!(text)
    } else {
        let mut blocks: Vec<Value> = images
            .iter()
            .map(|(media_type, data)| json!({ "type": "image", "source": { "type": "base64", "media_type": media_type, "data": data } }))
            .collect();
        blocks.push(json!({ "type": "text", "text": text }));
        Value::Array(blocks)
    };
    json!({ "type": "user", "message": { "role": "user", "content": content } })
}

fn control(request: Value) -> Value {
    json!({ "type": "control_request", "request_id": request_id(), "request": request })
}

/// A random version-4 UUID, for tagging a message so the CLI can tell when
/// Claude receives it.
pub fn new_uuid() -> String {
    use std::hash::{BuildHasher, Hasher};
    let random = || {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
        h.finish()
    };
    let (a, b) = (random(), random());
    let b = (b & 0x3fff_ffff_ffff_ffff) | 0x8000_0000_0000_0000; // RFC 4122 variant
    format!("{:08x}-{:04x}-4{:03x}-{:04x}-{:012x}", a >> 32, (a >> 16) & 0xffff, a & 0x0fff, b >> 48, b & 0xffff_ffff_ffff)
}

pub fn interrupt() -> Value {
    control(json!({ "subtype": "interrupt" }))
}

pub fn set_permission_mode(mode: &str) -> Value {
    control(json!({ "subtype": "set_permission_mode", "mode": mode }))
}

/// `None` switches back to the default model.
pub fn set_model(model: Option<&str>) -> Value {
    match model {
        Some(m) => control(json!({ "subtype": "set_model", "model": m })),
        None => control(json!({ "subtype": "set_model" })),
    }
}

/// Answer to a `can_use_tool` permission request.
pub fn permission_response(request_id: &str, response: Value) -> Value {
    json!({
        "type": "control_response",
        "response": { "subtype": "success", "request_id": request_id, "response": response }
    })
}

pub fn allow(input: &Value, updated_permissions: Option<&Value>) -> Value {
    let mut r = json!({ "behavior": "allow", "updatedInput": input });
    if let Some(p) = updated_permissions {
        r["updatedPermissions"] = p.clone();
    }
    r
}

pub fn deny(message: &str) -> Value {
    json!({ "behavior": "deny", "message": message })
}

/* ---------------------------------------------------- one-shot CLI calls */

/// Output of a short CLI call.
pub struct CliOutput {
    pub success: bool,
    pub stdout: String,
    pub stderr: String,
}

/// Runs `claude <args>` to completion, giving up after `timeout`.
pub fn run(args: &[&str], cwd: Option<&std::path::Path>, timeout: Duration) -> Result<CliOutput, CoreError> {
    let mut cmd = hidden_command(claude_bin());
    cmd.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    if let Some(dir) = cwd {
        cmd.current_dir(dir);
    }
    let mut child = cmd.spawn().map_err(CoreError::from_spawn)?;

    // Drain both pipes on threads so a chatty process can't block on a full pipe.
    let mut out = child.stdout.take().expect("piped stdout");
    let mut err = child.stderr.take().expect("piped stderr");
    let out_t = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = out.read_to_string(&mut s);
        s
    });
    let err_t = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = err.read_to_string(&mut s);
        s
    });

    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|e| CoreError::Unknown(e.to_string()))? {
            break status;
        }
        if start.elapsed() > timeout {
            let _ = child.kill();
            let _ = child.wait();
            return Err(CoreError::CliTimeout(format!("claude {}", args.join(" "))));
        }
        std::thread::sleep(Duration::from_millis(25));
    };
    Ok(CliOutput { success: status.success(), stdout: out_t.join().unwrap_or_default(), stderr: err_t.join().unwrap_or_default() })
}

/// Generates a short title for a new conversation with a small model, apart
/// from the main session: no tools, no hooks or MCP, nothing saved to disk.
pub fn generate_title(prompt: &str, answer: &str) -> Result<String, CoreError> {
    let ask = format!(
        "Write a short title for the following conversation: at most 6 words, in the same \
         language as the user's message, no quotes, no trailing period, no emoji. \
         Reply with ONLY the title.\n\nUser message:\n{}\n\nStart of the reply:\n{}",
        prompt.chars().take(1500).collect::<String>(),
        answer.chars().take(600).collect::<String>()
    );
    let tmp = std::env::temp_dir();
    let out = run(
        &[
            "-p",
            "--no-session-persistence",
            "--model",
            "haiku",
            "--tools",
            "",
            "--setting-sources",
            "",
            "--strict-mcp-config",
            "--disable-slash-commands",
            &ask,
        ],
        Some(&tmp),
        Duration::from_secs(60),
    )?;
    let line = out
        .stdout
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .ok_or_else(|| CoreError::Unknown("The model didn't return a title".into()))?;
    // Models sometimes prefix the answer with "Title:" (or "Judul:"); drop it.
    let lower = line.to_lowercase();
    let line = ["title:", "judul:"].iter().find(|p| lower.starts_with(*p)).map(|p| line[p.len()..].trim()).unwrap_or(line);
    Ok(line.trim_end_matches('.').to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_message_with_image_puts_text_last() {
        let m = user_message("hi", &[("image/png".into(), "AAAA".into())]);
        let c = m["message"]["content"].as_array().unwrap();
        assert_eq!(c[0]["type"], "image");
        assert_eq!(c[1]["text"], "hi");
    }

    #[test]
    fn plain_user_message_is_a_string() {
        assert_eq!(user_message("hi", &[])["message"]["content"], "hi");
    }
}
