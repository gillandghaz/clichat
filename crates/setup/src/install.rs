// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 gillandghaz and Clichat contributors

//! The work behind the wizard: putting Clichat on disk, adding its shortcuts
//! and its Settings › Apps entry, and taking all of it away again.
//!
//! Installing records every change it makes; if any step fails, the changes
//! are undone in reverse order, so a failed install leaves the machine as it
//! was (an earlier version included). Uninstalling first checks that nothing
//! is in use, so it doesn't stop halfway either.

use clichat_core::platform::{self, APP_NAME};
use clichat_core::update::{sha256_file, sha256_hex};
use serde::{Deserialize, Serialize};
use std::io;
use std::path::{Path, PathBuf};

mod payload {
    include!(concat!(env!("OUT_DIR"), "/payload.rs"));
}

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const MANIFEST: &str = "install.json";
#[cfg(windows)]
const APP_EXE: &str = "Clichat.exe";
#[cfg(not(windows))]
const APP_EXE: &str = "clichat";
#[cfg(windows)]
const UNINSTALL_EXE: &str = "uninstall.exe";
#[cfg(not(windows))]
const UNINSTALL_EXE: &str = "uninstall";
#[cfg(windows)]
const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Clichat";
/// Registered by the app for its notifications (see app/src/notify.rs).
#[cfg(windows)]
const AUMID_KEY: &str = r"Software\Classes\AppUserModelId\Clichat.Clichat";

/// What went wrong, why, and what the person can do about it.
#[derive(Clone, PartialEq, Debug)]
pub struct Failure {
    pub what: String,
    pub cause: String,
    pub fix: String,
}

impl Failure {
    fn new(what: impl Into<String>, cause: impl Into<String>, fix: impl Into<String>) -> Self {
        Self { what: what.into(), cause: cause.into(), fix: fix.into() }
    }

    /// Turns a file-system error into plain words.
    fn io(what: impl Into<String>, e: &io::Error) -> Self {
        let what = what.into();
        match e.raw_os_error() {
            // Sharing violation / lock violation.
            Some(32) | Some(33) => {
                Self::new(what, "Clichat is still open, so the file is in use.", "Close every Clichat window, then press Try again.")
            }
            // Disk full.
            Some(112) | Some(39) => Self::new(
                what,
                "There isn't enough free space on this drive.",
                "Free up some space, or go back and choose a folder on another drive.",
            ),
            _ if e.kind() == io::ErrorKind::PermissionDenied => Self::new(
                what,
                "Your account isn't allowed to write to this folder (it may need administrator rights).",
                "Go back and choose a folder inside your user folder, such as the suggested one.",
            ),
            _ => Self::new(what, e.to_string(), "Press Try again. If it keeps failing, choose another folder."),
        }
    }
}

/// Progress reports from the worker thread to the window.
pub enum Event {
    Step(f32, String),
    Done,
    Failed(Failure),
}

/// What the installer was asked to do; also saved as install.json so the
/// uninstaller knows exactly what to remove.
#[derive(Clone, Serialize, Deserialize, Default)]
pub struct Manifest {
    pub version: String,
    pub dir: PathBuf,
    pub start_menu: bool,
    pub desktop: bool,
    /// SHA-256 of each installed program file, to detect damage later.
    #[serde(default)]
    pub files: std::collections::BTreeMap<String, String>,
}

/// The state of an existing installation's program files.
#[derive(Clone, Debug, PartialEq)]
pub enum Health {
    Good,
    /// Installed by a version that recorded no checksums.
    Unknown,
    /// These files are missing or no longer match what was installed.
    Damaged(Vec<String>),
}

/// Re-checks every installed program file against the install record.
pub fn check_health(m: &Manifest) -> Health {
    if m.files.is_empty() {
        return Health::Unknown;
    }
    let bad: Vec<String> = m
        .files
        .iter()
        .filter(|(name, want)| sha256_file(&m.dir.join(name)).map(|got| &got != *want).unwrap_or(true))
        .map(|(name, _)| name.clone())
        .collect();
    if bad.is_empty() { Health::Good } else { Health::Damaged(bad) }
}

/// Reads back a file just written and compares it with the original.
fn verify_written(path: &Path, want: &str, what: &str) -> Result<(), Failure> {
    match sha256_file(path) {
        Ok(got) if got == want => Ok(()),
        _ => Err(Failure::new(
            format!("{what} wasn't written correctly"),
            "What is on disk differs from the original: the disk may be full or failing, or another program (such as an antivirus) changed the file.",
            "Free some space or choose another folder, then press Try again.",
        )),
    }
}

/// Update mode: the app closes itself after starting setup; wait (up to 30 s)
/// until its file is no longer in use.
fn wait_until_closed(exe: &Path, send: &impl Fn(Event)) {
    for i in 0..60 {
        match std::fs::OpenOptions::new().write(true).open(exe) {
            Err(e) if matches!(e.raw_os_error(), Some(32) | Some(33)) => {
                if i == 0 {
                    send(Event::Step(0.01, format!("Waiting for {APP_NAME} to close")));
                }
                std::thread::sleep(std::time::Duration::from_millis(500));
            }
            _ => return,
        }
    }
}

pub struct Removal {
    pub dir: PathBuf,
    pub settings: bool,
    pub history: bool,
}

/// Bytes setup would put on disk, for "Needs about N MB".
pub fn needed_bytes() -> u64 {
    let uninstaller = match payload::UNINSTALLER {
        Some(_) => payload::UNINSTALLER_SIZE,
        None => std::env::current_exe().ok().and_then(|p| p.metadata().ok()).map_or(0, |m| m.len()),
    };
    payload::APP_SIZE + uninstaller
}

/// Unpacks one embedded file and checks it against the checksum recorded
/// when setup was built.
fn unpack(packed: &[u8], what: &str, sha256: &str) -> Result<Vec<u8>, Failure> {
    let damaged =
        |why: String| Failure::new(format!("Couldn't unpack {what}"), why, "Download the setup file again, then run the new copy.");
    let bytes = miniz_oxide::inflate::decompress_to_vec(packed)
        .map_err(|e| damaged(format!("This setup file is damaged ({e:?}); it may not have downloaded completely.")))?;
    if !sha256.is_empty() && sha256_hex(&bytes) != sha256 {
        return Err(damaged("This setup file is damaged: what it carries doesn't match its checksum.".into()));
    }
    Ok(bytes)
}

pub fn default_dir() -> PathBuf {
    #[cfg(windows)]
    {
        dirs::data_local_dir().unwrap_or_else(std::env::temp_dir).join("Programs").join(APP_NAME)
    }
    #[cfg(not(windows))]
    {
        platform::home_dir().join(".local").join("opt").join(platform::APP_ID)
    }
}

fn read_manifest(dir: &Path) -> Option<Manifest> {
    let text = std::fs::read_to_string(dir.join(MANIFEST)).ok()?;
    serde_json::from_str(&text).ok()
}

/// Debug builds only: SETUP_TEST_DIR makes setup a sandbox that writes its
/// files there and leaves the registry and shortcuts alone.
fn sandbox() -> Option<PathBuf> {
    #[cfg(debug_assertions)]
    {
        std::env::var_os("SETUP_TEST_DIR").map(PathBuf::from)
    }
    #[cfg(not(debug_assertions))]
    {
        None
    }
}

/// The Clichat already on this machine, if any: where and which version.
pub fn existing() -> Option<Manifest> {
    // Tests install into a scratch folder and must not see the real installation.
    if let Some(dir) = sandbox() {
        return read_manifest(&dir);
    }
    #[cfg(windows)]
    {
        use winreg::{RegKey, enums::HKEY_CURRENT_USER};
        if let Ok(key) = RegKey::predef(HKEY_CURRENT_USER).open_subkey(UNINSTALL_KEY)
            && let Ok(dir) = key.get_value::<String, _>("InstallLocation")
        {
            let dir = PathBuf::from(dir);
            if let Some(m) = read_manifest(&dir) {
                return Some(m);
            }
        }
    }
    read_manifest(&default_dir())
}

/// Where the uninstaller should work: its own folder when it runs from an
/// installation, otherwise the registered one.
pub fn installed_dir() -> PathBuf {
    if let Some(here) = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf))
        && here.join(MANIFEST).exists()
    {
        return here;
    }
    existing().map(|m| m.dir).unwrap_or_else(default_dir)
}

/// The app's executable inside an installation folder.
pub fn app_path(dir: &Path) -> PathBuf {
    dir.join(APP_EXE)
}

/* ------------------------------------------------------------------ install */

/// One change, and how to take it back.
enum Undo {
    /// A file that didn't exist before.
    Created(PathBuf),
    /// A file that replaced an older one, kept aside at `.0` until the end.
    Replaced(PathBuf, PathBuf),
    /// A folder that didn't exist before (removed only if empty).
    Dir(PathBuf),
    #[cfg(windows)]
    RegKey(&'static str),
}

struct Journal(Vec<Undo>);

impl Journal {
    fn rollback(self) {
        for u in self.0.into_iter().rev() {
            match u {
                Undo::Created(p) => {
                    let _ = std::fs::remove_file(p);
                }
                Undo::Replaced(backup, p) => {
                    let _ = std::fs::remove_file(&p);
                    let _ = std::fs::rename(backup, p);
                }
                Undo::Dir(p) => {
                    let _ = std::fs::remove_dir(p);
                }
                #[cfg(windows)]
                Undo::RegKey(k) => {
                    use winreg::{RegKey, enums::HKEY_CURRENT_USER};
                    let _ = RegKey::predef(HKEY_CURRENT_USER).delete_subkey_all(k);
                }
            }
        }
    }

    /// Success: the kept-aside older files are no longer needed.
    fn commit(self) {
        for u in self.0 {
            if let Undo::Replaced(backup, _) = u {
                let _ = std::fs::remove_file(backup);
            }
        }
    }

    fn mkdirs(&mut self, dir: &Path) -> io::Result<()> {
        // Record every level we create, outermost first, so rollback removes them innermost first.
        let missing: Vec<PathBuf> = dir.ancestors().take_while(|p| !p.exists()).map(Path::to_path_buf).collect();
        std::fs::create_dir_all(dir)?;
        for p in missing.into_iter().rev() {
            self.0.push(Undo::Dir(p));
        }
        Ok(())
    }

    /// Writes `bytes` to `dest` without ever leaving a half-written file there.
    fn put(&mut self, dest: &Path, bytes: &[u8]) -> io::Result<()> {
        if dest.exists() {
            // Opening for writing fails while the program is running.
            std::fs::OpenOptions::new().write(true).open(dest)?;
        }
        let fresh = dest.with_extension("new");
        std::fs::write(&fresh, bytes)?;
        if dest.exists() {
            let backup = dest.with_extension("old");
            let _ = std::fs::remove_file(&backup);
            if let Err(e) = std::fs::rename(dest, &backup) {
                let _ = std::fs::remove_file(&fresh);
                return Err(e);
            }
            self.0.push(Undo::Replaced(backup, dest.to_path_buf()));
        } else {
            self.0.push(Undo::Created(dest.to_path_buf()));
        }
        std::fs::rename(&fresh, dest)
    }
}

pub fn install(plan: Manifest, wait_for_app: bool, send: impl Fn(Event)) {
    let mut journal = Journal(vec![]);
    if wait_for_app {
        wait_until_closed(&app_path(&plan.dir), &send);
    }
    match install_steps(&plan, &mut journal, &send) {
        Ok(()) => {
            journal.commit();
            send(Event::Step(1., "Done".into()));
            send(Event::Done);
        }
        Err(f) => {
            journal.rollback();
            send(Event::Failed(f));
        }
    }
}

fn install_steps(plan: &Manifest, j: &mut Journal, send: &impl Fn(Event)) -> Result<(), Failure> {
    let Some(packed) = payload::APP else {
        return Err(Failure::new(
            "This setup file has no Clichat inside",
            "It was built without the app (CLICHAT_PAYLOAD wasn't set when it was compiled).",
            "Download the setup file from the Releases page, or build it with scripts/package.ps1.",
        ));
    };
    send(Event::Step(0.02, format!("Unpacking {APP_EXE}")));
    let app = &unpack(packed, APP_EXE, payload::APP_SHA256)?;
    let app_hash = sha256_hex(app);
    let dir = &plan.dir;
    let pace = || std::thread::sleep(std::time::Duration::from_millis(120));

    send(Event::Step(0.05, format!("Creating {}", dir.display())));
    j.mkdirs(dir).map_err(|e| Failure::io("Couldn't create the install folder", &e))?;
    pace();

    send(Event::Step(0.2, format!("Copying {APP_EXE}")));
    let exe = app_path(dir);
    j.put(&exe, app).map_err(|e| Failure::io(format!("Couldn't copy {APP_EXE}"), &e))?;
    verify_written(&exe, &app_hash, APP_EXE)?;
    #[cfg(not(windows))]
    set_executable(&exe).map_err(|e| Failure::io(format!("Couldn't make {APP_EXE} runnable"), &e))?;
    pace();

    send(Event::Step(0.4, format!("Copying {UNINSTALL_EXE}")));
    let me = match payload::UNINSTALLER {
        Some(packed) => unpack(packed, UNINSTALL_EXE, payload::UNINSTALLER_SHA256)?,
        None => std::env::current_exe().and_then(std::fs::read).map_err(|e| Failure::io("Couldn't read this setup file", &e))?,
    };
    let uninstaller = dir.join(UNINSTALL_EXE);
    j.put(&uninstaller, &me).map_err(|e| Failure::io(format!("Couldn't copy {UNINSTALL_EXE}"), &e))?;
    let uninstaller_hash = sha256_hex(&me);
    verify_written(&uninstaller, &uninstaller_hash, UNINSTALL_EXE)?;
    #[cfg(not(windows))]
    set_executable(&uninstaller).map_err(|e| Failure::io(format!("Couldn't make {UNINSTALL_EXE} runnable"), &e))?;
    pace();

    send(Event::Step(0.55, "Saving the install record".into()));
    let mut m = plan.clone();
    m.version = VERSION.into();
    m.files = [(APP_EXE.to_string(), app_hash), (UNINSTALL_EXE.to_string(), uninstaller_hash)].into();
    let text = serde_json::to_string_pretty(&m).unwrap_or_default();
    j.put(&dir.join(MANIFEST), text.as_bytes()).map_err(|e| Failure::io("Couldn't save the install record", &e))?;
    pace();

    // Shortcuts are written fresh every time; an unchecked box removes an old one.
    if sandbox().is_some() {
        send(Event::Step(0.85, "Sandbox: skipping shortcuts and system entries".into()));
        return Ok(());
    }
    send(Event::Step(0.7, "Creating shortcuts".into()));
    for (want, path) in [(plan.start_menu, start_menu_shortcut()), (plan.desktop, desktop_shortcut())] {
        let Some(path) = path else { continue };
        if want {
            if let Some(parent) = path.parent() {
                j.mkdirs(parent).map_err(|e| Failure::io("Couldn't create a shortcut", &e))?;
            }
            write_shortcut(&path, dir, j).map_err(|e| Failure::io("Couldn't create a shortcut", &e))?;
        } else {
            let _ = std::fs::remove_file(&path);
        }
    }
    pace();

    send(Event::Step(0.85, "Registering with the system".into()));
    register(dir, j).map_err(|e| Failure::io("Couldn't register Clichat with the system", &e))?;
    pace();
    Ok(())
}

#[cfg(not(windows))]
fn set_executable(p: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o755))
}

#[cfg(windows)]
fn start_menu_shortcut() -> Option<PathBuf> {
    dirs::data_dir().map(|d| d.join(r"Microsoft\Windows\Start Menu\Programs").join(format!("{APP_NAME}.lnk")))
}

#[cfg(windows)]
fn desktop_shortcut() -> Option<PathBuf> {
    dirs::desktop_dir().map(|d| d.join(format!("{APP_NAME}.lnk")))
}

#[cfg(not(windows))]
fn start_menu_shortcut() -> Option<PathBuf> {
    dirs::data_dir().map(|d| d.join("applications").join(format!("{}.desktop", platform::APP_ID)))
}

#[cfg(not(windows))]
fn desktop_shortcut() -> Option<PathBuf> {
    dirs::desktop_dir().map(|d| d.join(format!("{}.desktop", platform::APP_ID)))
}

#[cfg(windows)]
fn write_shortcut(path: &Path, dir: &Path, j: &mut Journal) -> io::Result<()> {
    let backup = path.with_extension("lnk.old");
    let had = path.exists();
    if had {
        let _ = std::fs::remove_file(&backup);
        std::fs::rename(path, &backup)?;
    }
    let made = (|| {
        let mut link = mslnk::ShellLink::new(app_path(dir)).map_err(io::Error::other)?;
        link.set_working_dir(Some(platform::home_dir().display().to_string()));
        link.set_icon_location(Some(app_path(dir).display().to_string()));
        link.set_name(Some("A desktop chat app for Claude Code".into()));
        link.create_lnk(path).map_err(io::Error::other)
    })();
    if let Err(e) = made {
        if had {
            let _ = std::fs::rename(&backup, path);
        }
        return Err(e);
    }
    j.0.push(if had { Undo::Replaced(backup, path.to_path_buf()) } else { Undo::Created(path.to_path_buf()) });
    Ok(())
}

#[cfg(not(windows))]
fn write_shortcut(path: &Path, dir: &Path, j: &mut Journal) -> io::Result<()> {
    let text = format!(
        "[Desktop Entry]\nType=Application\nName={APP_NAME}\nComment=A desktop chat app for Claude Code\nExec=\"{}\"\nIcon={}\nTerminal=false\nCategories=Development;Utility;\nStartupWMClass={}\n",
        app_path(dir).display(),
        platform::APP_ID,
        platform::APP_ID
    );
    j.put(path, text.as_bytes())?;
    set_executable(path)
}

/// Windows: the Settings › Apps entry. Linux: the menu icon and a `clichat`
/// command in ~/.local/bin.
#[cfg(windows)]
fn register(dir: &Path, j: &mut Journal) -> io::Result<()> {
    use winreg::{RegKey, enums::HKEY_CURRENT_USER};
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let existed = hkcu.open_subkey(UNINSTALL_KEY).is_ok();
    let (key, _) = hkcu.create_subkey(UNINSTALL_KEY)?;
    if !existed {
        j.0.push(Undo::RegKey(UNINSTALL_KEY));
    }
    let uninstall = format!("\"{}\"", dir.join(UNINSTALL_EXE).display());
    let size_kb = (needed_bytes() / 1024) as u32;
    key.set_value("DisplayName", &APP_NAME)?;
    key.set_value("DisplayVersion", &VERSION)?;
    key.set_value("Publisher", &platform::PUBLISHER)?;
    key.set_value("DisplayIcon", &format!("{},0", app_path(dir).display()))?;
    key.set_value("InstallLocation", &dir.display().to_string())?;
    key.set_value("UninstallString", &uninstall)?;
    key.set_value("QuietUninstallString", &format!("{uninstall} --uninstall"))?;
    key.set_value("EstimatedSize", &size_kb)?;
    key.set_value("NoModify", &1u32)?;
    key.set_value("NoRepair", &1u32)?;
    Ok(())
}

#[cfg(not(windows))]
fn register(dir: &Path, j: &mut Journal) -> io::Result<()> {
    if let Some(icons) = dirs::data_dir().map(|d| d.join("icons/hicolor/256x256/apps")) {
        j.mkdirs(&icons)?;
        j.put(&icons.join(format!("{}.png", platform::APP_ID)), crate::assets::LOGO_PNG)?;
    }
    let bin = platform::home_dir().join(".local/bin");
    j.mkdirs(&bin)?;
    let link = bin.join(platform::APP_ID);
    if link.symlink_metadata().is_ok() {
        std::fs::remove_file(&link)?;
    }
    std::os::unix::fs::symlink(app_path(dir), &link)?;
    j.0.push(Undo::Created(link));
    Ok(())
}

/* ---------------------------------------------------------------- uninstall */

pub fn uninstall(r: Removal, send: impl Fn(Event)) {
    match uninstall_steps(&r, &send) {
        Ok(()) => {
            send(Event::Step(1., "Done".into()));
            send(Event::Done);
        }
        Err(f) => send(Event::Failed(f)),
    }
}

fn uninstall_steps(r: &Removal, send: &impl Fn(Event)) -> Result<(), Failure> {
    let dir = &r.dir;
    let exe = app_path(dir);
    let pace = || std::thread::sleep(std::time::Duration::from_millis(120));

    // Checked before anything is removed, so a running app never leaves a half-removed install.
    send(Event::Step(0.1, "Checking that Clichat is closed".into()));
    if exe.exists() {
        std::fs::OpenOptions::new().write(true).open(&exe).map_err(|e| {
            let mut f = Failure::io(format!("Couldn't remove {APP_EXE}"), &e);
            if e.raw_os_error() == Some(32) {
                f.fix = "Close every Clichat window, then press Try again. Nothing has been removed yet.".into();
            }
            f
        })?;
    }
    pace();

    if sandbox().is_none() {
        send(Event::Step(0.3, "Removing shortcuts".into()));
        for p in [start_menu_shortcut(), desktop_shortcut()].into_iter().flatten() {
            // Only our own shortcut names; harmless when they don't exist.
            let _ = std::fs::remove_file(p);
        }
        pace();

        send(Event::Step(0.45, "Removing the system entries".into()));
        unregister();
        pace();
    }

    send(Event::Step(0.6, "Removing program files".into()));
    for f in [exe.clone(), dir.join(MANIFEST)] {
        match std::fs::remove_file(&f) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(Failure::io(format!("Couldn't remove {}", f.display()), &e)),
        }
    }
    pace();

    if r.settings {
        send(Event::Step(0.75, "Removing Clichat's settings".into()));
        remove_tree(&platform::app_data_dir()).map_err(|e| Failure::io("Couldn't remove Clichat's settings", &e))?;
        pace();
    }
    if r.history {
        send(Event::Step(0.9, "Deleting chat history".into()));
        if let Some(projects) = clichat_core::sessions::config_dir().map(|d| d.join("projects")) {
            remove_tree(&projects).map_err(|e| Failure::io("Couldn't delete the chat history", &e))?;
        }
        pace();
    }

    // The uninstaller itself is removed after it exits (see `finish_uninstall`).
    let me = dir.join(UNINSTALL_EXE);
    if !is_current_exe(&me) {
        let _ = std::fs::remove_file(&me);
        let _ = std::fs::remove_dir(dir);
    }
    Ok(())
}

fn remove_tree(p: &Path) -> io::Result<()> {
    match std::fs::remove_dir_all(p) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        r => r,
    }
}

fn is_current_exe(p: &Path) -> bool {
    let canon = |p: &Path| p.canonicalize().ok();
    std::env::current_exe().ok().and_then(|me| canon(&me)).is_some_and(|me| canon(p) == Some(me))
}

#[cfg(windows)]
fn unregister() {
    use winreg::{RegKey, enums::HKEY_CURRENT_USER};
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let _ = hkcu.delete_subkey_all(UNINSTALL_KEY);
    let _ = hkcu.delete_subkey_all(AUMID_KEY);
}

#[cfg(not(windows))]
fn unregister() {
    let link = platform::home_dir().join(".local/bin").join(platform::APP_ID);
    // Only remove the command if it is our link, never someone else's program.
    if link.symlink_metadata().is_ok_and(|m| m.file_type().is_symlink()) {
        let _ = std::fs::remove_file(link);
    }
    if let Some(icon) = dirs::data_dir().map(|d| d.join(format!("icons/hicolor/256x256/apps/{}.png", platform::APP_ID))) {
        let _ = std::fs::remove_file(icon);
    }
}

/// Called as the uninstaller closes: a running program can't delete itself on
/// Windows, so a hidden helper waits a moment, then removes the uninstaller
/// and the (by then empty) install folder.
pub fn finish_uninstall(dir: &Path) {
    let me = dir.join(UNINSTALL_EXE);
    if !is_current_exe(&me) {
        return;
    }
    #[cfg(windows)]
    {
        let line = format!("ping -n 3 127.0.0.1 >nul & del /f /q \"{}\" & rmdir \"{}\"", me.display(), dir.display());
        use std::os::windows::process::CommandExt;
        // raw_arg: cmd has its own quoting rules, which Rust's argument escaping would break.
        let _ = platform::hidden_command("cmd").arg("/c").raw_arg(line).current_dir(std::env::temp_dir()).spawn();
    }
    #[cfg(not(windows))]
    {
        // Unix lets a running program unlink itself.
        let _ = std::fs::remove_file(&me);
        let _ = std::fs::remove_dir(dir);
    }
}

/// Starts the freshly installed app, detached from setup.
pub fn launch(dir: &Path) {
    let _ = std::process::Command::new(app_path(dir)).current_dir(platform::home_dir()).spawn();
}
