// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 gillandghaz and Clichat contributors

//! The setup window: a step rail on the left, one page on the right, and a
//! footer with Back / Next. The same window runs the installer and the
//! uninstaller.

use crate::install::{self, Event, Failure, Manifest, Removal};
use crate::style::{Palette, icon, palette};
use clichat_core::platform::{self, APP_NAME};
use gpui_kit::component::Disableable;
use gpui_kit::component::Sizable;
use gpui_kit::component::button::*;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::prelude::*;
use gpui_kit::*;
use std::path::PathBuf;

const LICENSE: &str = include_str!("../../../LICENSE");
const VERSION: &str = install::VERSION;
const RAIL: f32 = 196.;
const INSTALL_GUIDE: &str = "https://code.claude.com/docs/en/setup";

// Wording that differs between Windows and Linux desktops.
#[cfg(windows)]
mod words {
    pub const ADD_MENU: &str = "Add to the Start menu";
    pub const FIND_IT: &str = "You'll find it in the Start menu.";
    pub const REMOVES: &str = "This removes the app, its shortcuts and its entry in Settings › Apps.";
}
#[cfg(not(windows))]
mod words {
    pub const ADD_MENU: &str = "Add to the applications menu";
    pub const FIND_IT: &str = "You'll find it in your applications menu, or run clichat in a terminal.";
    pub const REMOVES: &str = "This removes the app, its menu entry, its shortcuts and the clichat command.";
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Install,
    Uninstall,
}

#[derive(Clone, PartialEq)]
enum Step {
    Welcome,
    License,
    Location,
    Confirm,
    Working,
    Done,
    Failed(Failure),
}

/// Whether the `claude` command is there for Clichat to run.
#[derive(Clone, PartialEq)]
enum ClaudeCheck {
    Checking,
    Found(String),
    Missing,
}

pub struct Wizard {
    mode: Mode,
    dark: bool,
    step: Step,
    claude: ClaudeCheck,
    dir: PathBuf,
    start_menu: bool,
    desktop: bool,
    launch: bool,
    remove_settings: bool,
    remove_history: bool,
    progress: f32,
    log: Vec<String>,
    license_scroll: ScrollHandle,
    /// The Clichat already installed, if setup is updating it.
    existing: Option<Manifest>,
    /// The existing installation's files, once checked.
    health: Option<install::Health>,
    /// Started by the app's updater: install straight away and reopen it.
    pub auto: bool,
}

impl Wizard {
    pub fn new(mode: Mode, update: bool, dark: bool, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut w = Self {
            mode,
            dark,
            step: if mode == Mode::Install { Step::Welcome } else { Step::Confirm },
            claude: ClaudeCheck::Checking,
            dir: install::default_dir(),
            start_menu: true,
            desktop: false,
            launch: true,
            remove_settings: false,
            remove_history: false,
            progress: 0.,
            log: vec![],
            license_scroll: ScrollHandle::new(),
            existing: None,
            health: None,
            auto: false,
        };
        match mode {
            Mode::Install => {
                w.check_claude(cx);
                // Updating keeps the earlier choices.
                if let Some(m) = install::existing() {
                    w.dir = m.dir.clone();
                    w.start_menu = m.start_menu;
                    w.desktop = m.desktop;
                    // An update from the app needs no questions: same folder, same choices.
                    w.auto = update;
                    w.check_health(m.clone(), cx);
                    w.existing = Some(m);
                }
            }
            Mode::Uninstall => w.dir = install::installed_dir(),
        }
        #[cfg(debug_assertions)]
        if let Ok(d) = std::env::var("SETUP_TEST_DIR") {
            w.dir = PathBuf::from(d);
        }
        #[cfg(debug_assertions)]
        w.debug_hooks();
        w
    }

    /// SETUP_TEST_STEP=welcome|license|location|confirm|working|done|failed,
    /// SETUP_TEST_CLAUDE=missing: show one page with sample content.
    #[cfg(debug_assertions)]
    fn debug_hooks(&mut self) {
        if std::env::var("SETUP_TEST_CLAUDE").is_ok_and(|v| v == "missing") {
            self.claude = ClaudeCheck::Missing;
        }
        let Ok(step) = std::env::var("SETUP_TEST_STEP") else { return };
        if step == "run" {
            return;
        }
        self.step = match step.as_str() {
            "license" => Step::License,
            "location" => Step::Location,
            "confirm" => Step::Confirm,
            "working" => {
                self.progress = 0.62;
                self.log = match self.mode {
                    Mode::Install => {
                        vec!["Copied Clichat.exe".into(), "Copied uninstall.exe".into(), "Creating shortcuts…".into()]
                    }
                    Mode::Uninstall => {
                        vec!["Closed Clichat".into(), "Removed the shortcuts".into(), "Removing program files…".into()]
                    }
                };
                Step::Working
            }
            "done" => Step::Done,
            "failed" => Step::Failed(Failure {
                what: "Couldn't copy Clichat.exe".into(),
                cause: "Clichat is still open, so Windows keeps the old file locked.".into(),
                fix: "Close every Clichat window, then press Try again.".into(),
            }),
            _ => Step::Welcome,
        };
    }

    /// Hashes the installed files in the background (tens of MB take a moment).
    fn check_health(&mut self, m: Manifest, cx: &mut Context<Self>) {
        let task = cx.background_executor().spawn(async move { install::check_health(&m) });
        cx.spawn(async move |this, cx| {
            let health = task.await;
            this.update(cx, |this, cx| {
                this.health = Some(health);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn check_claude(&mut self, cx: &mut Context<Self>) {
        let task = cx.background_executor().spawn(async move {
            let out = platform::hidden_command(platform::claude_bin()).arg("--version").output();
            match out {
                Ok(o) if o.status.success() => {
                    let v = String::from_utf8_lossy(&o.stdout);
                    ClaudeCheck::Found(v.split_whitespace().next().unwrap_or("").to_string())
                }
                _ => ClaudeCheck::Missing,
            }
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                #[cfg(debug_assertions)]
                if std::env::var("SETUP_TEST_CLAUDE").is_ok_and(|v| v == "missing") {
                    return;
                }
                this.claude = result;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn steps(&self) -> &'static [(&'static str, &'static str)] {
        match self.mode {
            Mode::Install => {
                &[("welcome", "Welcome"), ("license", "License"), ("location", "Location"), ("working", "Install"), ("done", "Finish")]
            }
            Mode::Uninstall => &[("confirm", "Confirm"), ("working", "Remove"), ("done", "Finish")],
        }
    }

    fn step_key(&self) -> &'static str {
        match self.step {
            Step::Welcome => "welcome",
            Step::License => "license",
            Step::Location => "location",
            Step::Confirm => "confirm",
            Step::Working | Step::Failed(_) => "working",
            Step::Done => "done",
        }
    }

    fn next(&mut self, cx: &mut Context<Self>) {
        self.step = match self.step {
            Step::Welcome => Step::License,
            Step::License => Step::Location,
            Step::Location | Step::Confirm | Step::Failed(_) => {
                self.start(cx);
                Step::Working
            }
            _ => return,
        };
        cx.notify();
    }

    /// Runs the install or uninstall on a worker thread and follows its progress.
    pub fn start(&mut self, cx: &mut Context<Self>) {
        self.step = Step::Working;
        self.progress = 0.;
        self.log.clear();
        let (tx, rx) = async_channel::unbounded::<Event>();
        let send = move |e| {
            let _ = tx.send_blocking(e);
        };
        match self.mode {
            Mode::Install => {
                let plan = Manifest {
                    version: VERSION.into(),
                    dir: self.dir.clone(),
                    start_menu: self.start_menu,
                    desktop: self.desktop,
                    ..Default::default()
                };
                let wait = self.auto;
                std::thread::spawn(move || install::install(plan, wait, send));
            }
            Mode::Uninstall => {
                let r = Removal { dir: self.dir.clone(), settings: self.remove_settings, history: self.remove_history };
                std::thread::spawn(move || install::uninstall(r, send));
            }
        }
        cx.spawn(async move |this, cx| {
            while let Ok(e) = rx.recv().await {
                let ok = this
                    .update(cx, |this, cx| {
                        match e {
                            Event::Step(p, line) => {
                                this.progress = p;
                                if line != "Done" {
                                    this.log.push(line);
                                }
                            }
                            Event::Done => {
                                this.step = Step::Done;
                                // An update reopens the app by itself.
                                if this.auto {
                                    install::launch(&this.dir);
                                    cx.quit();
                                }
                                // SETUP_TEST_FINISH=1: press Finish by itself (without opening the app).
                                #[cfg(debug_assertions)]
                                if std::env::var("SETUP_TEST_FINISH").is_ok() {
                                    if this.mode == Mode::Uninstall {
                                        install::finish_uninstall(&this.dir);
                                    }
                                    cx.quit();
                                }
                            }
                            Event::Failed(f) => this.step = Step::Failed(f),
                        }
                        cx.notify();
                    })
                    .is_ok();
                if !ok {
                    break;
                }
            }
        })
        .detach();
    }

    /// Finish: open the app if asked, tidy up after an uninstall, close.
    fn finish(&mut self, window: &mut Window) {
        match self.mode {
            Mode::Install if self.launch => install::launch(&self.dir),
            Mode::Uninstall => install::finish_uninstall(&self.dir),
            _ => {}
        }
        window.remove_window();
    }

    fn back(&mut self, cx: &mut Context<Self>) {
        self.step = match self.step {
            Step::License => Step::Welcome,
            Step::Location => Step::License,
            _ => return,
        };
        cx.notify();
    }

    fn choose_dir(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions { files: false, directories: true, multiple: false, prompt: None });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(mut p))) = paths.await
                && let Some(dir) = p.pop()
            {
                this.update(cx, |this, cx| {
                    // A chosen parent folder gets its own Clichat subfolder,
                    // so uninstalling never empties someone's folder.
                    this.dir = if dir.file_name().is_some_and(|n| n.eq_ignore_ascii_case(APP_NAME)) { dir } else { dir.join(APP_NAME) };
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
    }

    /* ---------------------------------------------------------------- views */

    fn rail(&self, c: Palette) -> Div {
        let current = self.step_key();
        let steps = self.steps();
        let at = steps.iter().position(|(k, _)| *k == current).unwrap_or(0);
        let failed = matches!(self.step, Step::Failed(_));
        div()
            .w(px(RAIL))
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .bg(c.side.opacity(0.92))
            .border_r_1()
            .border_color(c.line2)
            .px_4()
            .pt_2()
            .pb_4()
            .child(div().flex().items_center().gap_2().mb_6().child(img("app/logo.png").size(px(26.)).flex_none().rounded(px(6.))).child(
                div().flex().flex_col().child(div().text_size(px(15.)).font_weight(FontWeight::BOLD).child(APP_NAME)).child(
                    div().text_size(px(11.5)).text_color(c.ink3).child(match self.mode {
                        Mode::Install => "Setup",
                        Mode::Uninstall => "Uninstall",
                    }),
                ),
            ))
            .child(div().flex().flex_col().gap_1().children(steps.iter().enumerate().map(|(i, (_, label))| {
                let done = i < at || (i == at && self.step == Step::Done);
                let now = i == at && !done;
                let bad = now && failed;
                let badge = div()
                    .size(px(20.))
                    .flex_none()
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(11.))
                    .font_weight(FontWeight::BOLD)
                    .map(|d| {
                        if done {
                            d.bg(c.accent).child(icon("check", c.on_accent).size(px(12.)))
                        } else if bad {
                            d.bg(c.err).child(icon("x", c.on_accent).size(px(12.)))
                        } else if now {
                            d.bg(c.ink).text_color(c.paper).child(format!("{}", i + 1))
                        } else {
                            d.border_1().border_color(c.line).text_color(c.ink3).child(format!("{}", i + 1))
                        }
                    });
                div()
                    .relative()
                    .flex()
                    .items_center()
                    .gap_2p5()
                    .h(px(34.))
                    .px_2()
                    .rounded(px(7.))
                    .when(now, |d| d.bg(c.hover))
                    .child(badge)
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(if now {
                                c.ink
                            } else if done {
                                c.ink2
                            } else {
                                c.ink3
                            })
                            .when(now, |d| d.font_weight(FontWeight::BOLD))
                            .child(*label),
                    )
                    // The highlighter mark for "where I am now", as in the app.
                    .when(now, |d| {
                        d.child(div().absolute().left(px(-16.)).top(px(9.)).w(px(3.)).h(px(16.)).rounded_r(px(2.)).bg(if bad {
                            c.err
                        } else {
                            c.marker
                        }))
                    })
            })))
            .child(div().flex_1())
            .child(div().text_size(px(11.)).text_color(c.ink3).font_family(crate::style::MONO).child(format!("v{VERSION}")))
    }

    fn heading(&self, title: &str, sub: &str, c: Palette) -> Div {
        div()
            .flex()
            .flex_col()
            .gap_1()
            .mb_5()
            .child(div().text_size(px(21.)).font_weight(FontWeight::BOLD).child(title.to_string()))
            .child(div().text_size(px(13.5)).text_color(c.ink2).child(sub.to_string()))
    }

    /// A tinted card with an icon: used for checks, notes and warnings.
    fn note(&self, icon_name: &str, tint: Hsla, title: impl Into<SharedString>, body: Option<AnyElement>, c: Palette) -> Div {
        div()
            .flex()
            .gap_3()
            .p_3()
            .rounded(px(8.))
            .bg(c.sheet)
            .border_1()
            .border_color(c.line2)
            .child(div().pt(px(1.)).child(icon(icon_name, tint)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(div().text_size(px(13.)).font_weight(FontWeight::BOLD).child(title.into()))
                    .children(body),
            )
    }

    fn claude_note(&self, c: Palette, cx: &mut Context<Self>) -> Div {
        match &self.claude {
            ClaudeCheck::Checking => self.note("terminal", c.ink3, "Looking for Claude Code…", None, c),
            ClaudeCheck::Found(v) => self.note(
                "check",
                c.ok,
                format!("Claude Code {v} found"),
                Some(div().text_size(px(12.5)).text_color(c.ink2).child("Clichat will use it and your existing sign-in.").into_any_element()),
                c,
            ),
            ClaudeCheck::Missing => self.note(
                "alert",
                c.warn,
                "Claude Code isn't installed yet",
                Some(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .text_size(px(12.5))
                        .text_color(c.ink2)
                        .child("Clichat runs the claude command, so it needs Claude Code to chat. You can install Clichat now and add Claude Code afterwards.")
                        .child(
                            div().child(
                                Button::new("guide")
                                    .small()
                                    .label("Open the install guide")
                                    .on_click(cx.listener(|_, _, _, _| {
                                        let _ = platform::open_url(INSTALL_GUIDE);
                                    })),
                            ),
                        )
                        .into_any_element(),
                ),
                c,
            ),
        }
    }

    fn check(&self, id: &'static str, label: &'static str, on: bool, set: fn(&mut Self, bool), cx: &mut Context<Self>) -> Checkbox {
        let this = cx.entity().downgrade();
        Checkbox::new(id).label(label).checked(on).on_click(move |v, _, cx| {
            let v = *v;
            this.update(cx, |w, cx| {
                set(w, v);
                cx.notify();
            })
            .ok();
        })
    }

    fn page(&self, c: Palette, cx: &mut Context<Self>) -> Div {
        let body = div().flex_1().min_h_0().flex().flex_col();
        match (&self.step, self.mode) {
            (Step::Welcome, _) => body
                .child(self.heading("Install Clichat", "A desktop chat app for Claude Code.", c))
                .child(
                    div()
                        .text_size(px(13.5))
                        .text_color(c.ink2)
                        .mb_5()
                        .child("Clichat runs the same claude command you use in the terminal, with your settings, memory and sign-in, and shows it as a chat you can read, search and navigate."),
                )
                .when_some(self.existing.clone().filter(|_| !matches!(self.health, Some(install::Health::Damaged(_)))), |d, m| {
                    d.child(div().mb_3().child(self.note(
                        "retry",
                        c.accent,
                        if m.version == VERSION { format!("Reinstalls Clichat {VERSION}") } else { format!("Updates Clichat {} to {VERSION}", m.version) },
                        Some(div().text_size(px(12.5)).text_color(c.ink2).child("Your chats and settings stay as they are.").into_any_element()),
                        c,
                    )))
                })
                .when_some(self.health.clone().filter(|h| matches!(h, install::Health::Damaged(_))), |d, h| {
                    let install::Health::Damaged(files) = h else { return d };
                    d.child(div().mb_3().child(self.note(
                        "alert",
                        c.warn,
                        "Your Clichat installation is damaged",
                        Some(
                            div()
                                .text_size(px(12.5))
                                .text_color(c.ink2)
                                .child(format!("Missing or changed: {}. Setup will replace them with checked copies.", files.join(", ")))
                                .into_any_element(),
                        ),
                        c,
                    )))
                })
                .child(self.claude_note(c, cx)),
            (Step::License, _) => body
                .child(self.heading("License", "Clichat is free software under the GNU General Public License, version 3 or later.", c))
                .child(
                    div()
                        .text_size(px(12.5))
                        .text_color(c.ink2)
                        .mb_3()
                        .child("You don't need to accept it to use Clichat. It lets you share and change Clichat, as long as what you share keeps the author's notices and the same license."),
                )
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .relative()
                        .rounded(px(8.))
                        .bg(c.sheet)
                        .border_1()
                        .border_color(c.line2)
                        .child(
                            div()
                                .id("license")
                                .size_full()
                                .overflow_y_scroll()
                                .track_scroll(&self.license_scroll)
                                .px_4()
                                .py_3()
                                .font_family(crate::style::MONO)
                                .text_size(px(11.))
                                .text_color(c.ink2)
                                .child(LICENSE.to_string()),
                        )
                        .vertical_scrollbar(&self.license_scroll),
                ),
            (Step::Location, _) => body
                .child(self.heading("Where to install", "Clichat installs for you only. No administrator rights needed.", c))
                .child(div().text_size(px(12.)).font_weight(FontWeight::BOLD).text_color(c.ink3).mb_1p5().child("FOLDER"))
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .h(px(34.))
                                .px_3()
                                .flex()
                                .items_center()
                                .gap_2()
                                .rounded(px(7.))
                                .bg(c.sheet)
                                .border_1()
                                .border_color(c.line)
                                .child(icon("folder", c.ink3))
                                .child(div().flex_1().min_w_0().truncate().font_family(crate::style::MONO).text_size(px(12.)).child(self.dir.display().to_string())),
                        )
                        .child(Button::new("change").label("Change…").on_click(cx.listener(|this, _, _, cx| this.choose_dir(cx)))),
                )
                .child(div().mt_1p5().text_size(px(12.)).text_color(c.ink3).child(format!("Needs about {} MB.", install::needed_bytes().div_ceil(1_000_000))))
                .child(div().text_size(px(12.)).font_weight(FontWeight::BOLD).text_color(c.ink3).mt_6().mb_2().child("SHORTCUTS"))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2p5()
                        .child(self.check("start-menu", words::ADD_MENU, self.start_menu, |w, v| w.start_menu = v, cx))
                        .child(self.check("desktop", "Add a desktop shortcut", self.desktop, |w, v| w.desktop = v, cx)),
                ),
            (Step::Confirm, _) => body
                .child(self.heading("Uninstall Clichat", words::REMOVES, c))
                .child(self.note(
                    "folder",
                    c.ink3,
                    "Installed in",
                    Some(div().font_family(crate::style::MONO).text_size(px(12.)).text_color(c.ink2).truncate().child(self.dir.display().to_string()).into_any_element()),
                    c,
                ))
                .child(div().text_size(px(12.)).font_weight(FontWeight::BOLD).text_color(c.ink3).mt_6().mb_2().child("ALSO REMOVE"))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .child(self.check("rm-settings", "Clichat's settings (theme, starred chats, recent folders)", self.remove_settings, |w, v| w.remove_settings = v, cx))
                        .child(self.check("rm-history", "My chat history", self.remove_history, |w, v| w.remove_history = v, cx))
                        .when(self.remove_history, |d| {
                            d.child(self.note(
                                "alert",
                                c.err,
                                "This also deletes them from Claude Code",
                                Some(
                                    div()
                                        .text_size(px(12.5))
                                        .text_color(c.ink2)
                                        .child("Your chats are Claude Code's own history, shared with the terminal. They can't be brought back after this.")
                                        .into_any_element(),
                                ),
                                c,
                            ))
                        }),
                ),
            (Step::Working, mode) => {
                let pct = self.progress.clamp(0., 1.);
                body.child(match mode {
                    Mode::Install => self.heading("Installing…", "This takes a few seconds.", c),
                    Mode::Uninstall => self.heading("Removing…", "This takes a few seconds.", c),
                })
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(div().flex_1().h(px(6.)).rounded_full().bg(c.line2).child(div().h_full().rounded_full().w(relative(pct)).bg(c.accent)))
                        .child(div().w(px(36.)).flex().justify_end().font_family(crate::style::MONO).text_size(px(12.)).font_weight(FontWeight::BOLD).text_color(c.accent).child(format!("{:.0}%", pct * 100.))),
                )
                .child(div().mt_5().flex().flex_col().gap_1p5().children(self.log.iter().enumerate().map(|(i, line)| {
                    let last = i + 1 == self.log.len();
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .text_size(px(12.5))
                        .text_color(if last { c.ink } else { c.ink3 })
                        .child(if last { div().size(px(14.)).flex().items_center().justify_center().child(div().size(px(6.)).rounded_full().bg(c.accent)) } else { div().child(icon("check", c.ok).size(px(14.))) })
                        .child(line.clone())
                })))
            }
            (Step::Done, Mode::Install) => body
                .child(self.heading("Clichat is installed", words::FIND_IT, c))
                .when(self.claude == ClaudeCheck::Missing, |d| {
                    d.child(div().mb_4().child(self.note(
                        "alert",
                        c.warn,
                        "One more thing: install Claude Code",
                        Some(div().text_size(px(12.5)).text_color(c.ink2).child("Clichat can open now, but chatting needs Claude Code. It will show you how to add it.").into_any_element()),
                        c,
                    )))
                })
                .child(self.check("launch", "Open Clichat now", self.launch, |w, v| w.launch = v, cx)),
            (Step::Done, Mode::Uninstall) => body.child(self.heading(
                "Clichat has been removed",
                if self.remove_history { "The app, its settings and your chat history are gone." } else { "Your chat history is still there for Claude Code in the terminal." },
                c,
            )),
            (Step::Failed(f), mode) => body
                .child(self.heading(
                    match mode {
                        Mode::Install => "Installation didn't finish",
                        Mode::Uninstall => "Uninstall didn't finish",
                    },
                    match mode {
                        Mode::Install => "Nothing was left half-done: every change has been undone.",
                        Mode::Uninstall => "Clichat is still installed and works as before.",
                    },
                    c,
                ))
                .child(self.note(
                    "alert",
                    c.err,
                    f.what.clone(),
                    Some(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .text_size(px(12.5))
                            .text_color(c.ink2)
                            .child(div().child(format!("Why: {}", f.cause)))
                            .child(div().child(format!("Fix: {}", f.fix)))
                            .into_any_element(),
                    ),
                    c,
                )),
        }
    }

    fn footer(&self, c: Palette, cx: &mut Context<Self>) -> Div {
        let mut right = div().flex().gap_2();
        let cancel = |label: &'static str| Button::new("cancel").ghost().label(label).on_click(cx.listener(|_, _, w, _| w.remove_window()));
        match (&self.step, self.mode) {
            (Step::Welcome, _) => {
                right = right
                    .child(cancel("Cancel"))
                    .child(Button::new("next").primary().label("Next").on_click(cx.listener(|this, _, _, cx| this.next(cx))));
            }
            (Step::License, _) => {
                right = right
                    .child(Button::new("back").ghost().label("Back").on_click(cx.listener(|this, _, _, cx| this.back(cx))))
                    .child(Button::new("next").primary().label("Next").on_click(cx.listener(|this, _, _, cx| this.next(cx))));
            }
            (Step::Location, _) => {
                right = right
                    .child(Button::new("back").ghost().label("Back").on_click(cx.listener(|this, _, _, cx| this.back(cx))))
                    .child(Button::new("next").primary().label("Install").on_click(cx.listener(|this, _, _, cx| this.next(cx))));
            }
            (Step::Confirm, _) => {
                right = right.child(cancel("Cancel")).child(
                    Button::new("next")
                        .primary()
                        .bg(c.err)
                        .border_color(c.err)
                        .label("Uninstall")
                        .on_click(cx.listener(|this, _, _, cx| this.next(cx))),
                );
            }
            (Step::Working, _) => {
                right = right.child(Button::new("wait").primary().label("Please wait").disabled(true));
            }
            (Step::Done, _) => {
                right = right.child(Button::new("finish").primary().label("Finish").on_click(cx.listener(|this, _, w, _| this.finish(w))));
            }
            (Step::Failed(_), _) => {
                right = right
                    .child(cancel("Close"))
                    .child(Button::new("retry").primary().label("Try again").on_click(cx.listener(|this, _, _, cx| this.next(cx))));
            }
        }
        div()
            .flex_none()
            .flex()
            .items_center()
            .justify_between()
            .pt_3()
            .mt_4()
            .border_t_1()
            .border_color(c.line2)
            .child(div().text_size(px(11.5)).text_color(c.ink3).child(match self.mode {
                Mode::Install => "Free software under the GNU GPL v3 or later",
                Mode::Uninstall => "",
            }))
            .child(right)
    }

    fn titlebar(&self, c: Palette) -> impl IntoElement {
        let dot =
            |color: u32| div().size(px(11.)).flex_none().rounded_full().bg(rgb(color)).border_1().border_color(gpui::black().opacity(0.12));
        gpui_kit::component::TitleBar::new().pl_0().bg(c.paper).border_color(c.line2).child(
            div()
                .relative()
                .h_full()
                .flex_1()
                .child(div().w(px(RAIL)).h_full().bg(c.side.opacity(0.92)).border_r_1().border_color(c.line2))
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left(px(14.))
                        .flex()
                        .items_center()
                        .gap(px(7.))
                        .child(dot(0xFF5F57))
                        .child(dot(0xFEBC2E))
                        .child(dot(0x28C840)),
                ),
        )
    }
}

impl Render for Wizard {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = palette(self.dark);
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(c.paper)
            .font_family(crate::style::SANS)
            .text_size(px(14.))
            .text_color(c.ink)
            .child(self.titlebar(c))
            .child(div().flex_1().min_h_0().flex().child(self.rail(c)).child(
                div().flex_1().min_w_0().h_full().flex().flex_col().px_8().pt_4().pb_5().child(self.page(c, cx)).child(self.footer(c, cx)),
            ))
    }
}
