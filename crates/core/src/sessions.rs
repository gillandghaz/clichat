// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 gillandghaz and Clichat contributors

//! Claude Code session history: ~/.claude/projects/<project-folder>/<id>.jsonl
//!
//! - `list_all` scans every project (cached per file by size + modified time,
//!   since the files can add up to hundreds of MB).
//! - `load` returns a conversation for display.
//! - `append_title` appends a title line in the same format as the CLI's
//!   `/rename` (custom-title) or automatic titles (ai-title).

use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::UNIX_EPOCH;

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct SessionInfo {
    pub id: String,
    /// Project folder name in ~/.claude/projects.
    pub project: String,
    /// The session's original working folder (for --resume).
    pub cwd: String,
    pub title: String,
    /// "custom" (renamed by the user), "ai" (automatic) or "prompt" (first message).
    pub title_source: &'static str,
    /// Last modified time (milliseconds since the epoch).
    pub modified: u64,
}

#[derive(Clone, Default)]
struct Meta {
    cwd: Option<String>,
    custom: Option<String>,
    ai: Option<String>,
    first: Option<String>,
}

type Cache = HashMap<PathBuf, (u64, u64, Meta)>;

fn cache() -> &'static Mutex<Cache> {
    static C: OnceLock<Mutex<Cache>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Session ID: letters, digits and hyphens only (prevents path traversal).
pub fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

/// Project folder name: letters, digits, `-`, `_`, `.` (no `..`).
pub fn valid_project(p: &str) -> bool {
    !p.is_empty() && p.len() <= 255 && !p.contains("..") && p.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// Claude Code's config folder (`~/.claude`, or `CLAUDE_CONFIG_DIR`).
pub fn config_dir() -> Option<PathBuf> {
    if let Ok(dir) = std::env::var("CLAUDE_CONFIG_DIR") {
        return Some(PathBuf::from(dir));
    }
    dirs::home_dir().map(|h| h.join(".claude"))
}

fn projects_dir() -> Option<PathBuf> {
    config_dir().map(|d| d.join("projects"))
}

/// Claude Code names project folders after the working folder's path, with
/// every non-alphanumeric character replaced by `-` (C:\Users\X -> C--Users-X).
pub fn project_name(cwd: &str) -> String {
    cwd.trim_end_matches(['\\', '/']).chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect()
}

fn session_path(project: &str, id: &str) -> Result<PathBuf, String> {
    if !valid_project(project) || !valid_id(id) {
        return Err("Invalid session".into());
    }
    Ok(projects_dir().ok_or("Claude config folder not found")?.join(project).join(format!("{id}.jsonl")))
}

/// Text the user typed (not system messages or internal commands).
fn user_prompt_text(v: &Value) -> Option<String> {
    if v.get("isMeta").and_then(Value::as_bool) == Some(true) {
        return None;
    }
    let text = match v.pointer("/message/content")? {
        Value::String(s) => s.clone(),
        Value::Array(items) => items
            .iter()
            .filter(|b| b.get("type").and_then(Value::as_str) == Some("text"))
            .filter_map(|b| b.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join(" "),
        _ => return None,
    };
    let t = text.trim();
    if t.is_empty() || t.starts_with('<') || t.starts_with("[Request interrupted") {
        return None;
    }
    Some(t.to_string())
}

fn shorten(s: &str, max: usize) -> String {
    let one_line = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if one_line.chars().count() <= max { one_line } else { one_line.chars().take(max).collect::<String>() + "…" }
}

fn scan(path: &Path) -> Meta {
    let mut m = Meta::default();
    let Ok(file) = File::open(path) else { return m };
    for line in BufReader::new(file).lines().map_while(Result::ok) {
        // Check substrings first; parsing every line is too slow for large files.
        if line.contains("\"type\":\"custom-title\"") {
            if let Ok(v) = serde_json::from_str::<Value>(&line)
                && let Some(t) = v.get("customTitle").and_then(Value::as_str)
            {
                m.custom = Some(t.to_string());
            }
        } else if line.contains("\"type\":\"ai-title\"") {
            if let Ok(v) = serde_json::from_str::<Value>(&line)
                && let Some(t) = v.get("aiTitle").and_then(Value::as_str)
            {
                m.ai = Some(t.to_string());
            }
        } else if (m.first.is_none() || m.cwd.is_none()) && line.contains("\"type\":\"user\"") {
            if let Ok(v) = serde_json::from_str::<Value>(&line) {
                if v.get("type").and_then(Value::as_str) != Some("user") || v.get("isSidechain").and_then(Value::as_bool) == Some(true) {
                    continue;
                }
                if m.cwd.is_none() {
                    m.cwd = v.get("cwd").and_then(Value::as_str).map(String::from);
                }
                if m.first.is_none() {
                    m.first = user_prompt_text(&v);
                }
            }
        } else if m.cwd.is_none()
            && line.contains("\"cwd\":")
            && let Ok(v) = serde_json::from_str::<Value>(&line)
        {
            m.cwd = v.get("cwd").and_then(Value::as_str).map(String::from);
        }
    }
    m
}

/* ------------------------------------------------------------- trash */

/// Deleted sessions don't vanish right away: they're moved here and purged after 30 days.
const TRASH_DAYS: u64 = 30;

/// Where deleted sessions wait before being purged.
pub fn trash_dir() -> Option<PathBuf> {
    config_dir().map(|d| d.join("chat-ui-trash"))
}

fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Moves a session file (plus its `<id>/` folder and `<id>.jsonl.*` sidecars) to the trash.
fn move_to_trash(project: &str, id: &str) -> Result<(), String> {
    let src_dir = projects_dir().ok_or("Config folder not found")?.join(project);
    let dest_dir = trash_dir().ok_or("Config folder not found")?.join(project);
    std::fs::create_dir_all(&dest_dir).map_err(|e| e.to_string())?;
    let stamp = now_secs();

    let main = src_dir.join(format!("{id}.jsonl"));
    std::fs::rename(&main, dest_dir.join(format!("{stamp}__{id}.jsonl"))).map_err(|e| format!("Couldn't move session: {e}"))?;

    // Companions (subagents, plugin sidecars) move too; failures here aren't fatal.
    if let Ok(rd) = std::fs::read_dir(&src_dir) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name == id || name.starts_with(&format!("{id}.jsonl.")) {
                let _ = std::fs::rename(e.path(), dest_dir.join(format!("{stamp}__{name}")));
            }
        }
    }
    cache().lock().unwrap().remove(&main);
    Ok(())
}

/// Deletes one session (to the trash) at the user's request.
pub fn delete(project: &str, id: &str) -> Result<(), String> {
    session_path(project, id)?;
    move_to_trash(project, id)
}

/// Purges trash entries older than TRASH_DAYS.
fn purge_trash() {
    let Some(root) = trash_dir() else { return };
    let Ok(projects) = std::fs::read_dir(&root) else { return };
    let limit = now_secs().saturating_sub(TRASH_DAYS * 86_400);
    for proj in projects.flatten() {
        let Ok(rd) = std::fs::read_dir(proj.path()) else { continue };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let Some(stamp) = name.split("__").next().and_then(|s| s.parse::<u64>().ok()) else { continue };
            if stamp < limit {
                let p = e.path();
                let _ = if p.is_dir() { std::fs::remove_dir_all(p) } else { std::fs::remove_file(p) };
            }
        }
    }
}

/// A working folder counts as deleted only if the volume it lives on is present
/// (an unplugged USB drive or a disconnected network drive never clears sessions).
fn cwd_was_deleted(cwd: &str) -> bool {
    if cwd.is_empty() {
        return false;
    }
    let p = Path::new(cwd);
    p.is_absolute() && crate::platform::volume_root(p).exists() && !p.exists()
}

/// Every session from every project folder, newest first.
/// Sessions whose working folder was deleted are moved to the trash automatically.
pub fn list_all() -> Result<Vec<SessionInfo>, String> {
    static PURGED: OnceLock<()> = OnceLock::new();
    PURGED.get_or_init(purge_trash);

    let Some(root) = projects_dir() else { return Ok(vec![]) };
    let Ok(projects) = std::fs::read_dir(&root) else { return Ok(vec![]) };

    let mut out = Vec::new();
    let mut seen = Vec::new();
    for proj in projects.flatten() {
        let Some(project) = proj.file_name().to_str().map(String::from) else { continue };
        if !valid_project(&project) || !proj.path().is_dir() {
            continue;
        }
        let Ok(files) = std::fs::read_dir(proj.path()) else { continue };
        for entry in files.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("jsonl") {
                continue;
            }
            let Some(id) = path.file_stem().and_then(|s| s.to_str()).map(String::from) else {
                continue;
            };
            if !valid_id(&id) {
                continue;
            }
            let Ok(md) = entry.metadata() else { continue };
            let size = md.len();
            let modified = md.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_millis() as u64).unwrap_or(0);

            let cached =
                cache().lock().unwrap().get(&path).filter(|(s, m, _)| *s == size && *m == modified).map(|(_, _, meta)| meta.clone());
            let meta = cached.unwrap_or_else(|| {
                let meta = scan(&path);
                cache().lock().unwrap().insert(path.clone(), (size, modified, meta.clone()));
                meta
            });
            seen.push(path);

            if meta.cwd.as_deref().is_some_and(cwd_was_deleted) {
                let _ = move_to_trash(&project, &id);
                continue;
            }

            // Sessions without a user message aren't worth opening.
            let Some(first) = meta.first else { continue };
            let (title, title_source) = if let Some(t) = meta.custom {
                (t, "custom")
            } else if let Some(t) = meta.ai {
                (t, "ai")
            } else {
                (shorten(&first, 80), "prompt")
            };
            out.push(SessionInfo { id, project: project.clone(), cwd: meta.cwd.unwrap_or_default(), title, title_source, modified });
        }
    }
    // Drop cache entries for files that no longer exist.
    cache().lock().unwrap().retain(|p, _| seen.contains(p));

    out.sort_by_key(|s| std::cmp::Reverse(s.modified));
    Ok(out)
}

/// The user/assistant messages of a session, ready for the UI to render.
pub fn load(project: &str, id: &str) -> Result<Vec<Value>, String> {
    let path = session_path(project, id)?;
    let file = File::open(&path).map_err(|e| format!("Couldn't open session: {e}"))?;

    let mut out = Vec::new();
    for line in BufReader::new(file).lines().map_while(Result::ok) {
        if !(line.contains("\"type\":\"user\"") || line.contains("\"type\":\"assistant\"")) {
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
        let ty = v.get("type").and_then(Value::as_str).unwrap_or("");
        if (ty != "user" && ty != "assistant") || v.get("isSidechain").and_then(Value::as_bool) == Some(true) {
            continue;
        }
        let Some(message) = v.get("message").cloned() else { continue };
        out.push(serde_json::json!({
            "type": ty,
            "isMeta": v.get("isMeta").and_then(Value::as_bool).unwrap_or(false),
            "timestamp": v.get("timestamp").cloned().unwrap_or(Value::Null),
            "message": message,
        }));
    }
    Ok(out)
}

/// Appends a title line to the session file.
/// `custom = true`  → {"type":"custom-title","customTitle":..} (same as /rename)
/// `custom = false` → {"type":"ai-title","aiTitle":..}         (automatic title)
pub fn append_title(project: &str, id: &str, title: &str, custom: bool) -> Result<String, String> {
    let title = shorten(title.trim().trim_matches(['"', '\'', '`', '*']).trim(), 100);
    if title.is_empty() {
        return Err("Title can't be empty".into());
    }
    let path = session_path(project, id)?;
    if !path.is_file() {
        return Err("Session file doesn't exist yet".into());
    }
    let line = if custom {
        serde_json::json!({ "type": "custom-title", "customTitle": title, "sessionId": id })
    } else {
        serde_json::json!({ "type": "ai-title", "aiTitle": title, "sessionId": id })
    };

    let mut f = OpenOptions::new().read(true).append(true).open(&path).map_err(|e| format!("Couldn't open session: {e}"))?;
    // Make sure the new entry starts on its own line.
    let mut prefix = "";
    if f.metadata().map(|m| m.len()).unwrap_or(0) > 0 {
        let mut last = [0u8; 1];
        if f.seek(SeekFrom::End(-1)).is_ok() && f.read_exact(&mut last).is_ok() && last[0] != b'\n' {
            prefix = "\n";
        }
    }
    writeln!(f, "{prefix}{line}").map_err(|e| format!("Couldn't save title: {e}"))?;
    Ok(title)
}

/* ------------------------------------------------------- full-text search */

/// Cached chat text per file: (size, modified time, text).
type TextCache = Mutex<HashMap<PathBuf, (u64, u64, String)>>;

/// Plain text of a chat (what you and Claude wrote, no tool output), cached
/// per file by size and modified time.
fn chat_text(path: &Path) -> Option<String> {
    static CACHE: OnceLock<TextCache> = OnceLock::new();
    let meta = std::fs::metadata(path).ok()?;
    let mtime = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_secs();
    let cache = CACHE.get_or_init(Default::default);
    if let Some((len, m, text)) = cache.lock().ok()?.get(path)
        && *len == meta.len()
        && *m == mtime
    {
        return Some(text.clone());
    }
    let mut text = String::new();
    for line in BufReader::new(File::open(path).ok()?).lines().map_while(Result::ok) {
        if !(line.contains("\"type\":\"user\"") || line.contains("\"type\":\"assistant\"")) {
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
        if v.get("isSidechain").and_then(Value::as_bool) == Some(true) || v.get("isMeta").and_then(Value::as_bool) == Some(true) {
            continue;
        }
        match &v["message"]["content"] {
            Value::String(t) => push_line(&mut text, t),
            Value::Array(parts) => {
                for p in parts {
                    if p["type"] == "text"
                        && let Some(t) = p["text"].as_str()
                    {
                        push_line(&mut text, t);
                    }
                }
            }
            _ => {}
        }
    }
    if let Ok(mut c) = cache.lock() {
        c.insert(path.to_path_buf(), (meta.len(), mtime, text.clone()));
    }
    Some(text)
}

fn push_line(out: &mut String, t: &str) {
    // Skip the CLI's internal wrappers (<command-name>, <local-command-stdout> …).
    if t.trim_start().starts_with('<') {
        return;
    }
    // Markdown marks would only clutter the snippets.
    let plain = t.replace("**", "").replace('`', "");
    out.push_str(&plain.split_whitespace().collect::<Vec<_>>().join(" "));
    out.push('\n');
}

/// The chats whose text contains `query` (case-insensitive), each with a
/// short snippet around the first match.
pub fn search(sessions: &[SessionInfo], query: &str) -> Vec<(String, String)> {
    let q = query.trim().to_lowercase();
    if q.chars().count() < 2 {
        return vec![];
    }
    let mut hits = vec![];
    for s in sessions {
        let Ok(path) = session_path(&s.project, &s.id) else { continue };
        let Some(text) = chat_text(&path) else { continue };
        if let Some(snippet) = snippet(&text, &q) {
            hits.push((s.id.clone(), snippet));
        }
    }
    hits
}

/// About 70 characters around the first match, on one line.
fn snippet(text: &str, q: &str) -> Option<String> {
    let lower = text.to_lowercase();
    let at = lower.find(q)?;
    // Lowercasing can change byte lengths; map back by characters.
    let char_at = lower[..at].chars().count();
    let chars: Vec<char> = text.chars().collect();
    let start = char_at.saturating_sub(24);
    let end = (char_at + q.chars().count() + 46).min(chars.len());
    let body: String = chars[start..end].iter().map(|c| if *c == '\n' { ' ' } else { *c }).collect();
    Some(format!("{}{}{}", if start > 0 { "…" } else { "" }, body.trim(), if end < chars.len() { "…" } else { "" }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snippet_shows_text_around_the_match() {
        let text = "First line
The Smart App Control setting was turned on by Windows itself after evaluation.
";
        let s = snippet(text, "smart app").unwrap();
        assert!(s.contains("Smart App Control"), "{s}");
        assert!(!s.contains('\n'));
        assert_eq!(snippet(text, "bitlocker"), None);
    }

    #[test]
    fn deleted_cwd_detected() {
        let tmp = std::env::temp_dir();
        let gone = tmp.join("chat-ui-folder-that-does-not-exist");
        assert!(cwd_was_deleted(gone.to_str().unwrap()));
        assert!(!cwd_was_deleted(tmp.to_str().unwrap()));
        // A drive or volume that isn't mounted must not count as a "deleted folder".
        #[cfg(windows)]
        assert!(!cwd_was_deleted(r"Q:\no-such-drive"));
        #[cfg(unix)]
        assert!(!cwd_was_deleted("/media/nobody/no-such-usb/project"));
        // Relative and empty paths are ignored.
        assert!(!cwd_was_deleted("just/relative"));
        assert!(!cwd_was_deleted(""));
    }

    #[test]
    fn project_name_matches_cli() {
        assert_eq!(project_name(r"C:\Users\alice"), "C--Users-alice");
        assert_eq!(project_name("/home/user/code"), "-home-user-code");
    }
}
