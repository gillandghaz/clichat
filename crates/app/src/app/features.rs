// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 gillandghaz and Clichat contributors

//! Stage-B behaviour: option pickers, @ / menus, attachments, find, rename,
//! star and delete. Drawing lives in `view.rs`.

use super::*;
use clichat_core::fsnav::{self, DirListing};
use gpui_kit::component::input::InputState;

/* --------------------------------------------------------------- pickers */

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum PopupKind {
    Folder,
    Mode,
    Model,
    /// Account, usage and theme, opened from the sidebar's footer.
    Settings,
    /// How hard Claude thinks (`--effort`).
    Effort,
}

pub(super) struct Popup {
    pub kind: PopupKind,
    /// Where the click happened; the panel opens above it.
    pub at: Point<Pixels>,
    /// Folder picker: the folder being browsed and its contents.
    pub browse: PathBuf,
    pub listing: Option<Result<DirListing, String>>,
}

/// Permission modes, as the picker shows them.
pub(super) const MODES: &[(&str, &str, &str, &str)] = &[
    ("default", "Ask first", "shield", "Claude asks before editing files or running commands."),
    ("acceptEdits", "Allow edits", "file-edit", "File edits run right away; other actions still ask."),
    ("plan", "Plan first", "plan", "Claude only reads and drafts a plan for you to approve."),
    ("bypassPermissions", "No prompts", "zap", "Everything runs without asking. Use only in folders you trust."),
];

/// Effort choices: CLI value (empty for Auto), label, description.
pub(super) const EFFORTS: &[(&str, &str, &str)] = &[
    ("", "Auto", "The model decides how much to think"),
    ("low", "Low", "Fastest replies, light thinking"),
    ("medium", "Medium", "Balanced speed and depth"),
    ("high", "High", "More thinking for hard problems"),
    ("xhigh", "Extra high", "Deeper thinking, slower replies"),
    ("max", "Max", "The most thinking; uses your limits fastest"),
];

pub(super) fn effort_label(v: &str) -> &'static str {
    EFFORTS.iter().find(|e| e.0 == v).map_or("Auto", |e| e.1)
}

pub(super) fn mode_label(mode: &str) -> &'static str {
    MODES.iter().find(|m| m.0 == mode).map_or("Ask first", |m| m.1)
}

/* ----------------------------------------------------------------- menus */

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum MenuKind {
    File,
    Slash,
}

#[derive(Clone)]
pub(super) struct MenuItem {
    pub main: String,
    pub sub: String,
    pub insert: String,
    pub icon: Option<&'static str>,
}

pub(super) struct Menu {
    pub kind: MenuKind,
    /// Byte offset in the text where the token starts.
    pub start: usize,
    pub items: Vec<MenuItem>,
    pub sel: usize,
    pub loading: bool,
}

/// Finds an @-mention or a leading /command being typed at the end of `text`.
pub(super) fn detect_token(text: &str) -> Option<(MenuKind, usize, String)> {
    if let Some(q) = text.strip_prefix('/')
        && !q.contains(char::is_whitespace)
    {
        return Some((MenuKind::Slash, 0, q.to_string()));
    }
    let start = text.rfind(|c: char| c.is_whitespace()).map_or(0, |i| i + 1);
    let token = &text[start..];
    let q = token.strip_prefix('@')?;
    (!q.contains(['@', '"'])).then(|| (MenuKind::File, start, q.to_string()))
}

/* ----------------------------------------------------------- attachments */

#[derive(Clone, PartialEq, Eq)]
pub(super) enum AttachKind {
    File,
    Folder,
    Image,
}

#[derive(Clone)]
pub(super) struct Attachment {
    pub kind: AttachKind,
    pub path: Option<PathBuf>,
    pub name: String,
    pub media_type: String,
    pub data: String,
}

/* ------------------------------------------------------------------ find */

pub(super) struct Find {
    pub input: Entity<InputState>,
    /// Indexes of matching conversation items.
    pub hits: Vec<usize>,
    pub cur: usize,
}

/* ---------------------------------------------------------------- rename */

pub(super) struct Renaming {
    pub project: String,
    pub id: String,
    pub input: Entity<InputState>,
}

fn is_image_name(name: &str) -> bool {
    let lower = name.to_lowercase();
    [".png", ".jpg", ".jpeg", ".gif", ".webp"].iter().any(|e| lower.ends_with(e))
}

fn item_text(item: &Item) -> String {
    match item {
        Item::User { text, .. } | Item::Assistant { text, .. } | Item::Notice(text) | Item::Divider(text) => text.clone(),
        Item::Activity(tools) => {
            tools.iter().map(|t| format!("{} {}", t.name, tool_brief(&t.name, &t.input))).collect::<Vec<_>>().join("\n")
        }
        Item::Permission(p) => format!("{} {}", p.tool, tool_brief(&p.tool, &p.input)),
        Item::Error(e) => format!("{} {}", e.title, e.body),
        Item::TurnEnd { .. } => String::new(),
    }
}

impl ChatApp {
    /* ---------------------------------------------------------- pickers */

    pub(super) fn open_popup(&mut self, kind: PopupKind, at: Point<Pixels>, cx: &mut Context<Self>) {
        if self.popup.as_ref().is_some_and(|p| p.kind == kind) {
            self.popup = None;
        } else {
            if kind == PopupKind::Folder && self.running {
                self.conv.push(Item::Notice("Claude is still working. Stop it (Esc) before changing folders.".into()));
                cx.notify();
                return;
            }
            self.popup = Some(Popup { kind, at, browse: self.cwd.clone(), listing: None });
            if kind == PopupKind::Folder {
                self.browse(self.cwd.clone(), cx);
            }
            if kind == PopupKind::Model && self.cli.is_none() && self.settings.models.is_empty() {
                // The model list arrives with the CLI handshake.
                let _ = self.ensure_process(cx);
            }
        }
        cx.notify();
    }

    pub(super) fn close_popup(&mut self, cx: &mut Context<Self>) {
        if self.popup.take().is_some() {
            cx.notify();
        }
    }

    pub(super) fn browse(&mut self, dir: PathBuf, cx: &mut Context<Self>) {
        if let Some(p) = self.popup.as_mut() {
            p.browse = dir.clone();
            p.listing = None;
        }
        let path = dir.display().to_string();
        let task = cx.background_spawn(async move { fsnav::list_dir(&path) });
        cx.spawn(async move |this, cx| {
            let listing = task.await;
            this.update(cx, |this, cx| {
                if let Some(p) = this.popup.as_mut().filter(|p| p.browse == dir) {
                    p.listing = Some(listing);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Recently used working folders (from history), excluding the current one.
    pub(super) fn recent_folders(&self) -> Vec<String> {
        let mut seen = HashSet::new();
        let current = self.cwd.display().to_string().to_lowercase();
        self.sessions
            .iter()
            .filter(|s| !s.cwd.is_empty() && std::path::Path::new(&s.cwd).is_dir())
            .filter(|s| s.cwd.to_lowercase() != current && seen.insert(s.cwd.to_lowercase()))
            .take(6)
            .map(|s| s.cwd.clone())
            .collect()
    }

    pub(super) fn use_folder(&mut self, dir: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.popup = None;
        // Remembered even when it is already in use (e.g. an old chat's folder),
        // so it stays the working folder for every new chat and restart.
        self.settings.cwd = Some(dir.clone());
        self.settings.save();
        if dir == self.cwd {
            cx.notify();
            return;
        }
        self.cwd = dir;
        self.new_chat(&NewChat, window, cx);
    }

    pub(super) fn set_mode(&mut self, mode: &str, cx: &mut Context<Self>) {
        self.popup = None;
        self.settings.permission_mode = mode.to_string();
        self.settings.save();
        if self.cli.is_some() {
            if mode == "bypassPermissions" {
                // Only settable at start: restart (resuming) before the next message.
                if self.running {
                    self.restart_needed = true;
                    self.conv.push(Item::Notice("No-prompts mode applies from your next message.".into()));
                } else {
                    self.stop_process();
                }
            } else if self.send_json(&cli::set_permission_mode(mode)).is_err() {
                self.stop_process();
            }
        }
        cx.notify();
    }

    /// Effort is fixed when the CLI starts, so a running session restarts
    /// (resuming the same chat) before the next message.
    pub(super) fn set_effort(&mut self, effort: &str, cx: &mut Context<Self>) {
        self.popup = None;
        if self.settings.effort == effort {
            cx.notify();
            return;
        }
        self.settings.effort = effort.to_string();
        self.settings.save();
        if self.cli.is_some() {
            if self.running {
                self.restart_needed = true;
                self.conv.push(Item::Notice("The new effort level applies from your next message.".into()));
            } else {
                self.stop_process();
            }
        }
        cx.notify();
    }

    pub(super) fn set_model(&mut self, model: &str, cx: &mut Context<Self>) {
        self.popup = None;
        self.settings.model = model.to_string();
        self.settings.save();
        if self.cli.is_some() {
            let m = Some(model).filter(|m| *m != "default");
            if self.send_json(&cli::set_model(m)).is_err() {
                self.stop_process();
            }
        }
        cx.notify();
    }

    /* ------------------------------------------------------------ menus */

    pub(super) fn update_menu(&mut self, cx: &mut Context<Self>) {
        let text = self.input.read(cx).value().to_string();
        let Some((kind, start, query)) = detect_token(&text) else {
            if self.menu.take().is_some() {
                cx.notify();
            }
            return;
        };
        match kind {
            MenuKind::Slash => {
                if self.commands.is_empty() && self.cli.is_none() {
                    let _ = self.ensure_process(cx);
                }
                let q = query.to_lowercase();
                let mut items: Vec<_> = self
                    .commands
                    .iter()
                    .filter(|(name, _)| name.to_lowercase().contains(&q))
                    .map(|(name, desc)| MenuItem { main: format!("/{name}"), sub: desc.clone(), insert: format!("/{name} "), icon: None })
                    .collect();
                items.sort_by_key(|i| i.main.to_lowercase().find(&q).unwrap_or(usize::MAX));
                items.truncate(40);
                let loading = self.commands.is_empty();
                self.menu = Some(Menu { kind, start, items, sel: 0, loading });
            }
            MenuKind::File => {
                self.menu = Some(Menu { kind, start, items: vec![], sel: 0, loading: true });
                let cwd = self.cwd.display().to_string();
                let task = cx.background_spawn(async move { fsnav::search_files(&cwd, &query) });
                cx.spawn(async move |this, cx| {
                    let files = task.await;
                    this.update(cx, |this, cx| {
                        if let Some(m) = this.menu.as_mut().filter(|m| m.kind == MenuKind::File && m.start == start) {
                            m.items = files
                                .into_iter()
                                .map(|f| {
                                    let (dir, name) = f.rsplit_once('/').map_or(("", f.as_str()), |(d, n)| (d, n));
                                    let quoted = if f.contains(' ') { format!("@\"{f}\" ") } else { format!("@{f} ") };
                                    MenuItem {
                                        main: name.to_string(),
                                        sub: dir.to_string(),
                                        insert: quoted,
                                        icon: Some(if is_image_name(&f) { "image" } else { "file" }),
                                    }
                                })
                                .collect();
                            m.loading = false;
                            m.sel = 0;
                            cx.notify();
                        }
                    })
                    .ok();
                })
                .detach();
            }
        }
        cx.notify();
    }

    pub(super) fn choose_menu(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(m) = self.menu.take() else { return };
        let Some(item) = m.items.get(ix) else { return };
        let text = self.input.read(cx).value().to_string();
        let new_text = format!("{}{}", &text[..m.start.min(text.len())], item.insert);
        // Caret right after what was inserted, ready to type the arguments.
        let end = new_text.len();
        self.input.update(cx, |s, cx| {
            s.set_value(new_text, window, cx);
            s.set_selected_range(end..end, cx);
            s.focus(window, cx);
        });
        cx.notify();
    }

    pub(super) fn move_menu(&mut self, delta: isize, cx: &mut Context<Self>) -> bool {
        let Some(m) = self.menu.as_mut().filter(|m| !m.items.is_empty()) else { return false };
        let n = m.items.len() as isize;
        m.sel = ((m.sel as isize + delta).rem_euclid(n)) as usize;
        cx.notify();
        true
    }

    /* ------------------------------------------------------ attachments */

    pub(super) fn pick_files(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: true, prompt: None });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = paths.await {
                this.update(cx, |this, cx| {
                    for p in paths {
                        this.attach_path(p);
                    }
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
    }

    pub(super) fn attach_path(&mut self, path: PathBuf) {
        if self.attachments.iter().any(|a| a.path.as_ref() == Some(&path)) {
            return;
        }
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let shown = path.display().to_string();
        let is_image = matches!(
            path.extension().and_then(|e| e.to_str()).map(|e| e.to_lowercase()).as_deref(),
            Some("png" | "jpg" | "jpeg" | "gif" | "webp")
        );
        if is_image {
            match fsnav::read_image(&shown) {
                Ok(img) => self.attachments.push(Attachment {
                    kind: AttachKind::Image,
                    path: Some(path),
                    name,
                    media_type: img.media_type,
                    data: img.data,
                }),
                Err(e) => self.conv.add_error(errors::explain(ErrorKind::ImageTooLarge, format!("{name}: {e}"))),
            }
        } else {
            let kind = if path.is_dir() { AttachKind::Folder } else { AttachKind::File };
            self.attachments.push(Attachment { kind, path: Some(path), name, media_type: String::new(), data: String::new() });
        }
    }

    /// Ctrl+V with an image (or copied files) on the clipboard attaches them.
    /// Returns true if it handled the paste.
    pub(super) fn paste_attachments(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(item) = cx.read_from_clipboard() else { return false };
        let mut handled = false;
        for entry in item.entries() {
            match entry {
                ClipboardEntry::Image(img) => {
                    if img.bytes.len() > 5 * 1024 * 1024 {
                        self.conv.add_error(errors::explain(ErrorKind::ImageTooLarge, "pasted image is larger than 5 MB"));
                    } else {
                        let n = self.attachments.iter().filter(|a| a.kind == AttachKind::Image).count() + 1;
                        let mime = img.format.mime_type();
                        let ext = mime.rsplit('/').next().unwrap_or("png");
                        self.attachments.push(Attachment {
                            kind: AttachKind::Image,
                            path: None,
                            name: format!("pasted-{n}.{ext}"),
                            media_type: mime.to_string(),
                            data: fsnav::base64_encode(&img.bytes),
                        });
                    }
                    handled = true;
                }
                ClipboardEntry::ExternalPaths(paths) => {
                    for p in paths.paths() {
                        self.attach_path(p.clone());
                    }
                    handled = true;
                }
                _ => {}
            }
        }
        if handled {
            cx.notify();
        }
        handled
    }

    /// Path as Claude Code expects it in an @-mention (relative to the working folder).
    fn mention(&self, path: &std::path::Path) -> String {
        let rel = path.strip_prefix(&self.cwd).unwrap_or(path).display().to_string().replace('\\', "/");
        if rel.contains(' ') { format!("@\"{rel}\"") } else { format!("@{rel}") }
    }

    /// Builds the outgoing message (text + @-mentions + images) and clears the tray.
    pub(super) fn take_attachments(&mut self, text: &str) -> (String, Vec<(String, String)>, Vec<String>, usize) {
        let atts = std::mem::take(&mut self.attachments);
        let mentions: Vec<String> =
            atts.iter().filter(|a| a.kind != AttachKind::Image).filter_map(|a| a.path.as_ref().map(|p| self.mention(p))).collect();
        let images: Vec<(String, String)> =
            atts.iter().filter(|a| a.kind == AttachKind::Image).map(|a| (a.media_type.clone(), a.data.clone())).collect();
        let mut full = text.to_string();
        if !mentions.is_empty() {
            if !full.is_empty() {
                full.push_str("\n\n");
            }
            full.push_str(&mentions.join(" "));
        }
        if full.is_empty() && !images.is_empty() {
            full = "See the attached image.".into();
        }
        let names = atts.iter().filter(|a| a.kind != AttachKind::Image).map(|a| a.name.clone()).collect();
        (full, images.clone(), names, images.len())
    }

    /* ------------------------------------------------------------- find */

    pub(super) fn toggle_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.find.take().is_some() {
            self.input.update(cx, |s, cx| s.focus(window, cx));
            cx.notify();
            return;
        }
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Find in this chat"));
        cx.subscribe_in(&input, window, |this: &mut Self, _, ev: &InputEvent, _w, cx| match ev {
            InputEvent::Change => this.run_find(cx),
            InputEvent::PressEnter { shift, .. } => this.step_find(if *shift { -1 } else { 1 }, cx),
            _ => {}
        })
        .detach();
        input.update(cx, |s, cx| s.focus(window, cx));
        self.find = Some(Find { input, hits: vec![], cur: 0 });
        cx.notify();
    }

    pub(super) fn run_find(&mut self, cx: &mut Context<Self>) {
        let Some(f) = self.find.as_mut() else { return };
        let q = f.input.read(cx).value().to_lowercase();
        f.hits = if q.trim().is_empty() {
            vec![]
        } else {
            self.conv.items.iter().enumerate().filter(|(_, it)| item_text(it).to_lowercase().contains(&q)).map(|(i, _)| i).collect()
        };
        f.cur = f.hits.len().saturating_sub(1);
        if let Some(&ix) = f.hits.get(f.cur) {
            self.list.scroll_to(ListOffset { item_ix: ix, offset_in_item: px(0.) });
        }
        cx.notify();
    }

    fn step_find(&mut self, delta: isize, cx: &mut Context<Self>) {
        let Some(f) = self.find.as_mut().filter(|f| !f.hits.is_empty()) else { return };
        let n = f.hits.len() as isize;
        f.cur = ((f.cur as isize + delta).rem_euclid(n)) as usize;
        let ix = f.hits[f.cur];
        self.list.scroll_to(ListOffset { item_ix: ix, offset_in_item: px(0.) });
        cx.notify();
    }

    pub(super) fn find_step(&mut self, delta: isize, cx: &mut Context<Self>) {
        self.step_find(delta, cx);
    }

    /* ------------------------------------------- jump between your messages */

    pub(super) fn jump_message(&mut self, dir: isize, cx: &mut Context<Self>) {
        let users: Vec<usize> =
            self.conv.items.iter().enumerate().filter(|(_, it)| matches!(it, Item::User { .. })).map(|(i, _)| i).collect();
        if users.is_empty() {
            return;
        }
        let cur = self.list.logical_scroll_top().item_ix;
        let target = if dir < 0 {
            users.iter().rev().find(|&&i| i < cur).or(users.first())
        } else {
            users.iter().find(|&&i| i > cur).or(users.last())
        };
        if let Some(&ix) = target {
            self.jump_to(ix, cx);
        }
    }

    /// Scrolls to an item and highlights it for a moment.
    pub(super) fn jump_to(&mut self, ix: usize, cx: &mut Context<Self>) {
        self.flash = Some(ix);
        // `scroll_to` (unlike reveal) also pauses tail-following, which would
        // otherwise snap straight back to the newest message. Following resumes
        // once the reader scrolls back to the bottom.
        self.list.scroll_to(ListOffset { item_ix: ix, offset_in_item: px(0.) });
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(1200)).await;
            this.update(cx, |this, cx| {
                if this.flash == Some(ix) {
                    this.flash = None;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /* ---------------------------------------------- rename, star, delete */

    pub(super) fn start_rename(&mut self, project: String, id: String, current: String, window: &mut Window, cx: &mut Context<Self>) {
        let input = cx.new(|cx| {
            let mut s = InputState::new(window, cx);
            s.set_value(current, window, cx);
            s
        });
        cx.subscribe_in(&input, window, |this: &mut Self, _, ev: &InputEvent, _w, cx| match ev {
            InputEvent::PressEnter { .. } | InputEvent::Blur => this.finish_rename(true, cx),
            _ => {}
        })
        .detach();
        input.update(cx, |s, cx| s.focus(window, cx));
        self.renaming = Some(Renaming { project, id, input });
        cx.notify();
    }

    pub(super) fn finish_rename(&mut self, save: bool, cx: &mut Context<Self>) {
        let Some(r) = self.renaming.take() else { return };
        let title = r.input.read(cx).value().trim().to_string();
        cx.notify();
        if !save || title.is_empty() {
            return;
        }
        let (project, id) = (r.project, r.id);
        let task = cx.background_spawn(async move { sessions::append_title(&project, &id, &title, true).map(|t| (id, t)) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                match result {
                    Ok((id, title)) => {
                        if this.session.id.as_deref() == Some(id.as_str()) {
                            this.session.title = Some(title);
                            this.session.title_source = Some("custom".into());
                        }
                        this.refresh_sessions(cx);
                    }
                    Err(e) => this.conv.add_error(errors::explain(ErrorKind::Unknown, format!("Couldn't rename the chat: {e}"))),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn toggle_star(&mut self, id: &str, cx: &mut Context<Self>) {
        self.settings.toggle_star(id);
        self.settings.save();
        cx.notify();
    }

    pub(super) fn delete_session(&mut self, project: String, id: String, window: &mut Window, cx: &mut Context<Self>) {
        self.confirm_delete = None;
        if self.session.id.as_deref() == Some(id.as_str()) {
            self.new_chat(&NewChat, window, cx);
        }
        let task = cx.background_spawn(async move { sessions::delete(&project, &id).map(|_| id) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                match result {
                    Ok(id) => {
                        this.settings.starred.retain(|s| s != &id);
                        this.settings.save();
                        this.refresh_sessions(cx);
                    }
                    Err(e) => this.conv.add_error(errors::explain(ErrorKind::Unknown, format!("Couldn't delete the chat: {e}"))),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /* ----------------------------------------------------- Esc priority */

    /// Esc closes the innermost thing first: menu, picker, find, rename; then stops Claude.
    pub(super) fn escape(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.menu.take().is_some() || self.popup.take().is_some() {
        } else if self.renaming.is_some() {
            self.finish_rename(false, cx);
        } else if self.find.is_some() {
            self.toggle_find(window, cx);
        } else if self.running || self.can_pause_auto_continue() {
            // Stops Claude, or while idle pauses auto-continue (and any countdown).
            self.stop(&StopClaude, window, cx);
        } else {
            return false;
        }
        cx.notify();
        true
    }
}

/* ---------------------------------------------------------------- export */

impl ChatApp {
    /// The chat as Markdown: your messages, Claude's replies, the tools it
    /// used (one line each) and any errors.
    pub(super) fn chat_markdown(&self) -> String {
        let title = self.session.title.clone().unwrap_or_else(|| "New chat".into());
        let mut out = format!(
            "# {title}\n\n_Exported from Clichat on {}. Working folder: `{}`._\n",
            jiff::ZonedDateTime::now().strftime("%B %-d, %Y at %-I:%M %p"),
            self.cwd.display()
        );
        for it in &self.conv.items {
            match it {
                Item::User { text, attachments, .. } => {
                    out.push_str("\n## You\n\n");
                    out.push_str(text.trim());
                    out.push('\n');
                    for a in attachments {
                        out.push_str(&format!("\n- Attached: `{a}`"));
                    }
                    if !attachments.is_empty() {
                        out.push('\n');
                    }
                }
                Item::Assistant { text, .. } if !text.trim().is_empty() => {
                    out.push_str("\n## Claude\n\n");
                    out.push_str(text.trim());
                    out.push('\n');
                }
                Item::Activity(tools) => {
                    out.push('\n');
                    for t in tools {
                        let brief = tool_brief(&t.name, &t.input);
                        let line = brief.lines().next().unwrap_or("").replace('`', "'");
                        let brief: String =
                            if line.chars().count() > 160 { line.chars().take(160).collect::<String>() + "…" } else { line };
                        let failed = matches!(t.result, Some((_, true)));
                        out.push_str(&format!("> {} `{}`{}\n", t.name, brief, if failed { " (failed)" } else { "" }));
                    }
                }
                Item::Permission(p) => {
                    if let Some(a) = &p.answered {
                        out.push_str(&format!("\n> {a}\n"));
                    }
                }
                Item::Error(e) => out.push_str(&format!("\n> **{}** {}\n", e.title, e.body)),
                _ => {}
            }
        }
        out
    }

    /// Asks where to save, then writes the chat as a `.md` file.
    pub(super) fn export_markdown(&mut self, cx: &mut Context<Self>) {
        let text = self.chat_markdown();
        let title = self.session.title.clone().unwrap_or_else(|| "Chat".into());
        let name: String = title
            .chars()
            .map(|c| if c.is_alphanumeric() || c == ' ' || c == '-' { c } else { ' ' })
            .collect::<String>()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let name = format!("{}.md", if name.is_empty() { "Chat".to_string() } else { name.chars().take(80).collect() });
        let dir = dirs::download_dir().unwrap_or_else(platform::home_dir);
        let path = cx.prompt_for_new_path(&dir, Some(&name));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(path))) = path.await else { return };
            let result = std::fs::write(&path, text);
            this.update(cx, |this, cx| {
                this.conv.push(Item::Notice(match result {
                    Ok(()) => format!("Exported to {}", path.display()),
                    Err(e) => format!("Couldn't save {}: {e}", path.display()),
                }));
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    // Not `super::*`: that would bring in GPUI's own `test` macro.
    use super::{MenuKind, detect_token};

    #[test]
    fn detects_mentions_and_commands() {
        assert!(matches!(detect_token("/rev"), Some((MenuKind::Slash, 0, q)) if q == "rev"));
        assert!(detect_token("/review now").is_none());
        assert!(matches!(detect_token("look at @src/ma"), Some((MenuKind::File, 8, q)) if q == "src/ma"));
        assert!(detect_token("plain text").is_none());
    }
}
