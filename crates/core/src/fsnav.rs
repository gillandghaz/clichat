// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 gillandghaz and Clichat contributors

//! File navigation for the UI: folder contents (working-folder picker),
//! file search for @-mentions, and reading attached images.

use serde::Serialize;
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DirListing {
    pub path: String,
    pub parent: Option<String>,
    pub dirs: Vec<String>,
}

/// Direct subfolders of `path` (for the working-folder picker).
pub fn list_dir(path: &str) -> Result<DirListing, String> {
    let p = Path::new(path);
    let rd = std::fs::read_dir(p).map_err(|e| format!("Can't open folder: {e}"))?;
    let mut dirs: Vec<String> = rd
        .flatten()
        .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
        .filter_map(|e| e.file_name().to_str().map(String::from))
        .filter(|n| !n.starts_with('.') && !n.starts_with('$'))
        .collect();
    dirs.sort_by_key(|a| a.to_lowercase());
    dirs.truncate(400);
    Ok(DirListing {
        path: p.to_string_lossy().into_owned(),
        parent: p.parent().map(|q| q.to_string_lossy().into_owned()).filter(|s| !s.is_empty()),
        dirs,
    })
}

/// Folders that are almost never what the user means by "@file":
/// build output, dependencies, caches, and Windows' AppData.
const SKIP_DIRS: &[&str] = &[
    ".git",
    "node_modules",
    "target",
    "dist",
    "build",
    ".next",
    ".venv",
    "venv",
    "__pycache__",
    ".idea",
    ".vscode",
    ".gradle",
    "out",
    "bin",
    "obj",
    ".cache",
    "AppData",
    "Application Data",
    "Local Settings",
];
const MAX_FILES: usize = 20_000;
const MAX_DEPTH: usize = 8;

type FileCache = HashMap<PathBuf, (Instant, Vec<String>)>;

fn file_cache() -> &'static Mutex<FileCache> {
    static C: OnceLock<Mutex<FileCache>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(HashMap::new()))
}

/// All files under `root` (relative paths, `/` separators), breadth-first so
/// shallow files are found first, limited by depth and count.
fn walk(root: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut queue = VecDeque::from([(root.to_path_buf(), 0usize)]);
    while let Some((dir, depth)) = queue.pop_front() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let name = e.file_name();
            let Some(name) = name.to_str() else { continue };
            let Ok(ft) = e.file_type() else { continue };
            let path = e.path();
            if ft.is_dir() {
                if depth < MAX_DEPTH && !SKIP_DIRS.contains(&name) && !name.starts_with('.') {
                    queue.push_back((path, depth + 1));
                }
            } else if let Ok(rel) = path.strip_prefix(root) {
                out.push(rel.to_string_lossy().replace('\\', "/"));
                if out.len() >= MAX_FILES {
                    return out;
                }
            }
        }
    }
    out
}

/// Files in the working folder matching `query` (for @-mentions). Cached for 20 seconds.
pub fn search_files(cwd: &str, query: &str) -> Vec<String> {
    let root = PathBuf::from(cwd);
    let files = {
        let mut cache = file_cache().lock().unwrap();
        match cache.get(&root) {
            Some((t, f)) if t.elapsed() < Duration::from_secs(20) => f.clone(),
            _ => {
                let f = walk(&root);
                cache.insert(root.clone(), (Instant::now(), f.clone()));
                f
            }
        }
    };

    let q = query.to_lowercase().replace('\\', "/");
    let mut scored: Vec<(u8, usize, &String)> = files
        .iter()
        .filter_map(|f| {
            let lower = f.to_lowercase();
            let name = lower.rsplit('/').next().unwrap_or(&lower);
            let score = if q.is_empty() {
                3
            } else if name.starts_with(&q) {
                0
            } else if name.contains(&q) {
                1
            } else if lower.contains(&q) {
                2
            } else {
                return None;
            };
            Some((score, f.len(), f))
        })
        .collect();
    scored.sort();
    scored.into_iter().take(40).map(|(_, _, f)| f.clone()).collect()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageData {
    pub media_type: String,
    pub data: String,
    pub name: String,
}

/// Reads an attached image as base64 (max 5 MB, the API limit).
pub fn read_image(path: &str) -> Result<ImageData, String> {
    let p = Path::new(path);
    let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    let media_type = match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        _ => return Err("Unsupported image type (use png, jpg, gif or webp)".into()),
    };
    let bytes = std::fs::read(p).map_err(|e| format!("Can't read image: {e}"))?;
    if bytes.len() > 5 * 1024 * 1024 {
        return Err("Image is larger than 5 MB".into());
    }
    Ok(ImageData {
        media_type: media_type.into(),
        data: base64_encode(&bytes),
        name: p.file_name().and_then(|n| n.to_str()).unwrap_or("image").into(),
    })
}

/// Standard base64 (with padding), used for image attachments.
pub fn base64_encode(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = (b[0] as u32) << 16 | (b[1] as u32) << 8 | b[2] as u32;
        s.push(T[(n >> 18) as usize & 63] as char);
        s.push(T[(n >> 12) as usize & 63] as char);
        s.push(if chunk.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        s.push(if chunk.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_known_vectors() {
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert_eq!(base64_encode(b"foo"), "Zm9v");
        assert_eq!(base64_encode(b"foobar"), "Zm9vYmFy");
    }
}
