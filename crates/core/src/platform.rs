// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 gillandghaz and Clichat contributors

//! Everything that differs between Windows and Linux lives here, so the rest of
//! the code stays platform-neutral.

use std::path::{Path, PathBuf};
use std::process::Command;

/// Product identifiers shared by the app, the installer and the uninstaller.
pub const APP_NAME: &str = "Clichat";
pub const APP_ID: &str = "clichat";
pub const PUBLISHER: &str = "Clichat contributors";

/// Path of the `claude` executable. Can be overridden with the `CLAUDE_BIN` env var.
pub fn claude_bin() -> String {
    std::env::var("CLAUDE_BIN").unwrap_or_else(|_| "claude".to_string())
}

/// A command that never flashes a console window on Windows.
pub fn hidden_command(program: impl AsRef<std::ffi::OsStr>) -> Command {
    #[allow(unused_mut)]
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd.env_remove("CLAUDECODE").env_remove("CLAUDE_CODE_ENTRYPOINT");
    cmd
}

/// Folder for this app's own settings and caches (never Claude Code's data).
/// Windows: %LOCALAPPDATA%\clichat. Linux: ~/.local/share/clichat.
pub fn app_data_dir() -> PathBuf {
    dirs::data_local_dir().unwrap_or_else(std::env::temp_dir).join(APP_ID)
}

/// The root of the volume a path lives on: `D:\` on Windows; on Linux the
/// mount point for removable/network media (`/media/<user>/<vol>`,
/// `/run/media/<user>/<vol>`, `/mnt/<vol>`) or `/` for everything else.
pub fn volume_root(path: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        path.ancestors().last().map(Path::to_path_buf).unwrap_or_default()
    }
    #[cfg(not(windows))]
    {
        use std::path::Component;
        let parts: Vec<_> = path
            .components()
            .filter_map(|c| match c {
                Component::Normal(s) => s.to_str(),
                _ => None,
            })
            .collect();
        let depth = match parts.as_slice() {
            ["media", _, _, ..] => 3,
            ["run", "media", _, _, ..] => 4,
            ["mnt", _, ..] => 2,
            _ => 0,
        };
        let mut root = PathBuf::from("/");
        root.extend(parts.iter().take(depth));
        root
    }
}

/// Opens a visible terminal window running `command_line` (used for
/// `claude auth login`, which needs a browser and an interactive prompt).
pub fn open_in_terminal(command_line: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        Command::new("cmd")
            .args(["/c", "start", "Claude sign-in", "cmd", "/k", command_line])
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("Couldn't open a terminal: {e}"))
    }
    #[cfg(not(windows))]
    {
        // Try the common terminals; the first one that starts wins.
        let shell = format!("{command_line}; echo; read -p 'Press Enter to close…' _");
        let candidates: [(&str, &[&str]); 7] = [
            ("x-terminal-emulator", &["-e", "sh", "-c"]),
            ("gnome-terminal", &["--", "sh", "-c"]),
            ("konsole", &["-e", "sh", "-c"]),
            ("xfce4-terminal", &["-x", "sh", "-c"]),
            ("kitty", &["sh", "-c"]),
            ("alacritty", &["-e", "sh", "-c"]),
            ("xterm", &["-e", "sh", "-c"]),
        ];
        for (term, args) in candidates {
            if Command::new(term).args(args).arg(&shell).spawn().is_ok() {
                return Ok(());
            }
        }
        Err(format!("No terminal found. Run `{command_line}` in a terminal yourself."))
    }
}

/// Opens a URL in the default browser.
pub fn open_url(url: &str) -> Result<(), String> {
    #[cfg(windows)]
    let result = hidden_command("rundll32").args(["url.dll,FileProtocolHandler", url]).spawn();
    #[cfg(not(windows))]
    let result = Command::new("xdg-open").arg(url).spawn();
    result.map(|_| ()).map_err(|e| format!("Couldn't open the browser: {e}"))
}

/// Opens a file with its default app (editor, viewer …).
pub fn open_path(path: &Path) -> Result<(), String> {
    if !path.exists() {
        return Err(format!("{} no longer exists.", path.display()));
    }
    #[cfg(windows)]
    let result = hidden_command("rundll32").arg("url.dll,FileProtocolHandler").arg(path).spawn();
    #[cfg(not(windows))]
    let result = Command::new("xdg-open").arg(path).spawn();
    result.map(|_| ()).map_err(|e| format!("Couldn't open {}: {e}", path.display()))
}

/// Shows a file in the system file manager (selected, where supported).
pub fn reveal_path(path: &Path) -> Result<(), String> {
    if !path.exists() {
        return Err(format!("{} no longer exists.", path.display()));
    }
    #[cfg(windows)]
    let result = {
        use std::os::windows::process::CommandExt;
        Command::new("explorer").raw_arg(format!("/select,\"{}\"", path.display())).spawn()
    };
    #[cfg(not(windows))]
    let result = Command::new("xdg-open").arg(path.parent().unwrap_or(path)).spawn();
    result.map(|_| ()).map_err(|e| format!("Couldn't show {}: {e}", path.display()))
}

/// The user's home folder, used as the default working folder.
pub fn home_dir() -> PathBuf {
    dirs::home_dir().unwrap_or_else(|| PathBuf::from("."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn volume_root_windows() {
        assert_eq!(volume_root(Path::new(r"C:\Projects\x")), PathBuf::from(r"C:\"));
    }

    #[cfg(not(windows))]
    #[test]
    fn volume_root_linux() {
        assert_eq!(volume_root(Path::new("/home/a/code")), PathBuf::from("/"));
        assert_eq!(volume_root(Path::new("/media/a/USB/x")), PathBuf::from("/media/a/USB"));
        assert_eq!(volume_root(Path::new("/run/media/a/USB/x")), PathBuf::from("/run/media/a/USB"));
        assert_eq!(volume_root(Path::new("/mnt/c/Users")), PathBuf::from("/mnt/c"));
    }
}
