// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 gillandghaz and Clichat contributors

//! Updates: asking GitHub for the latest release, and fetching its setup
//! file safely.
//!
//! Nothing is installed without the person asking for it. A download is only
//! run after its size and SHA-256 match what the release publishes; anything
//! else is deleted. Requests go through the system's `curl` (built into
//! Windows 10 and 11, standard on Linux), so the app carries no HTTP stack.

use crate::platform;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};

/// The version of this build.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const LATEST: &str = "https://api.github.com/repos/gillandghaz/clichat/releases/latest";
const SUMS: &str = "SHA256SUMS.txt";
#[cfg(windows)]
const ASSET: &str = "Clichat-Setup.exe";
#[cfg(not(windows))]
const ASSET: &str = "clichat-setup-linux-x86_64";

/// A newer release and where its files are.
#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    /// The release page, with its notes.
    pub page: String,
    asset_url: String,
    asset_size: u64,
    sums_url: String,
}

/// "v1.2.3" or "1.2.3" → (1, 2, 3).
pub fn parse_version(s: &str) -> Option<(u64, u64, u64)> {
    let mut it = s.trim().trim_start_matches('v').split('.').map(|p| p.split(['-', '+']).next().unwrap_or("").parse::<u64>());
    Some((it.next()?.ok()?, it.next()?.ok()?, it.next().unwrap_or(Ok(0)).ok()?))
}

pub fn is_newer(latest: &str, current: &str) -> bool {
    matches!((parse_version(latest), parse_version(current)), (Some(l), Some(c)) if l > c)
}

/// The release fields we need, if it carries a setup file for this system.
pub fn parse_release(v: &Value) -> Option<Release> {
    if v["draft"].as_bool() == Some(true) || v["prerelease"].as_bool() == Some(true) {
        return None;
    }
    let assets = v["assets"].as_array()?;
    let find = |name: &str| assets.iter().find(|a| a["name"] == name);
    let asset = find(ASSET)?;
    Some(Release {
        version: v["tag_name"].as_str()?.trim_start_matches('v').to_string(),
        page: v["html_url"].as_str().unwrap_or("https://github.com/gillandghaz/clichat/releases").to_string(),
        asset_url: asset["browser_download_url"].as_str()?.to_string(),
        asset_size: asset["size"].as_u64().unwrap_or(0),
        sums_url: find(SUMS)?["browser_download_url"].as_str()?.to_string(),
    })
}

/// The hash `SHA256SUMS.txt` lists for `name` (`<hex>  <name>` or `<hex> *<name>`).
pub fn expected_hash(sums: &str, name: &str) -> Option<String> {
    sums.lines().find_map(|line| {
        let (hash, file) = line.trim().split_once(char::is_whitespace)?;
        (file.trim().trim_start_matches('*') == name && hash.len() == 64).then(|| hash.to_ascii_lowercase())
    })
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

/// SHA-256 of a file, read in pieces so large files don't fill memory.
pub fn sha256_file(path: &Path) -> std::io::Result<String> {
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex(&hasher.finalize()))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn curl() -> std::process::Command {
    #[cfg(windows)]
    let program = std::env::var_os("SystemRoot")
        .map(|r| PathBuf::from(r).join("System32").join("curl.exe"))
        .filter(|p| p.is_file())
        .unwrap_or_else(|| PathBuf::from("curl.exe"));
    #[cfg(not(windows))]
    let program = PathBuf::from("curl");
    let mut cmd = platform::hidden_command(program);
    cmd.args(["--fail", "--silent", "--show-error", "--location", "--proto", "=https", "--max-time", "300"]);
    cmd.args(["--user-agent", &format!("Clichat/{VERSION}")]);
    cmd
}

/// Runs curl; on failure says why in plain words.
fn fetch(url: &str, out: Option<&Path>) -> Result<Vec<u8>, String> {
    let mut cmd = curl();
    cmd.arg("--header").arg("Accept: application/vnd.github+json");
    if let Some(p) = out {
        cmd.arg("--output").arg(p);
    }
    let result = cmd.arg(url).output().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            "The curl program wasn't found on this computer, so Clichat can't download. Install curl, or download the new version from the Releases page.".to_string()
        } else {
            format!("Clichat couldn't start curl ({e}). Download the new version from the Releases page instead.")
        }
    })?;
    if result.status.success() {
        return Ok(result.stdout);
    }
    Err(match result.status.code() {
        Some(6) | Some(7) | Some(28) | Some(35) => "Clichat couldn't reach GitHub. Check your internet connection, then try again.".into(),
        Some(22) => "GitHub didn't have the file Clichat asked for. Try again later, or open the Releases page.".into(),
        Some(23) => "Clichat couldn't save the download (the disk may be full). Free some space, then try again.".into(),
        _ => format!("The download failed ({}). Try again later.", String::from_utf8_lossy(&result.stderr).trim()),
    })
}

/// The latest release, if it is newer than this build.
pub fn check() -> Result<Option<Release>, String> {
    check_against(VERSION)
}

/// The latest release, if it is newer than `current`.
pub fn check_against(current: &str) -> Result<Option<Release>, String> {
    let body = fetch(LATEST, None)?;
    let v: Value =
        serde_json::from_slice(&body).map_err(|_| "GitHub sent an answer Clichat couldn't read. Try again later.".to_string())?;
    Ok(parse_release(&v).filter(|r| is_newer(&r.version, current)))
}

/// Downloads the setup file and checks it against the published size and
/// SHA-256. Returns its path, ready to run; deletes it if it doesn't match.
pub fn download(r: &Release) -> Result<PathBuf, String> {
    let dir = std::env::temp_dir().join(format!("{}-update", platform::APP_ID));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| format!("Clichat couldn't create a folder for the download ({e})."))?;
    let sums = String::from_utf8_lossy(&fetch(&r.sums_url, None)?).to_string();
    let want = expected_hash(&sums, ASSET).ok_or_else(|| {
        "The release doesn't list a checksum for this setup file, so Clichat won't run it. Download it from the Releases page instead."
            .to_string()
    })?;
    let file = dir.join(ASSET);
    fetch(&r.asset_url, Some(&file))?;
    let reject = |why: &str| {
        let _ = std::fs::remove_dir_all(&dir);
        Err(format!("{why} so Clichat deleted it without running it. Try again; if it keeps happening, download from the Releases page."))
    };
    let size = std::fs::metadata(&file).map(|m| m.len()).unwrap_or(0);
    if r.asset_size > 0 && size != r.asset_size {
        return reject("The download is incomplete (its size is wrong),");
    }
    match sha256_file(&file) {
        Ok(got) if got == want => {}
        _ => return reject("The download doesn't match its published checksum,"),
    }
    #[cfg(not(windows))]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755));
    }
    Ok(file)
}

/// Starts the downloaded setup in update mode; it waits for Clichat to close.
pub fn start_setup(setup: &Path) -> Result<(), String> {
    std::process::Command::new(setup)
        .arg("--update")
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Clichat couldn't start the new setup ({e}). Run it yourself from {}.", setup.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn compares_versions() {
        assert_eq!(parse_version("v0.2.1"), Some((0, 2, 1)));
        assert_eq!(parse_version("1.10"), Some((1, 10, 0)));
        assert!(is_newer("0.2.10", "0.2.9"));
        assert!(is_newer("v1.0.0", "0.9.9"));
        assert!(!is_newer("0.2.1", "0.2.1"));
        assert!(!is_newer("0.2.0", "0.2.1"));
        assert!(!is_newer("not-a-version", "0.2.1"));
    }

    #[test]
    fn reads_checksums() {
        let sums = format!("{}  {ASSET}\n{} *other.bin\n", "a".repeat(64), "b".repeat(64));
        assert_eq!(expected_hash(&sums, ASSET), Some("a".repeat(64)));
        assert_eq!(expected_hash(&sums, "other.bin"), Some("b".repeat(64)));
        assert_eq!(expected_hash(&sums, "missing"), None);
        assert_eq!(sha256_hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }

    #[test]
    fn picks_this_systems_setup_file() {
        let v = json!({
            "tag_name": "v9.9.9", "html_url": "https://example.test/r", "draft": false, "prerelease": false,
            "assets": [
                {"name": ASSET, "browser_download_url": "https://example.test/setup", "size": 42},
                {"name": SUMS, "browser_download_url": "https://example.test/sums", "size": 1}
            ]
        });
        let r = parse_release(&v).unwrap();
        assert_eq!((r.version.as_str(), r.asset_size), ("9.9.9", 42));
        let mut draft = v.clone();
        draft["draft"] = json!(true);
        assert_eq!(parse_release(&draft), None);
        let mut no_sums = v;
        no_sums["assets"] = json!([{"name": ASSET, "browser_download_url": "x", "size": 1}]);
        assert_eq!(parse_release(&no_sums), None, "no checksum file, no update");
    }
}
