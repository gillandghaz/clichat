// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 gillandghaz and Clichat contributors

//! Window layout: sidebar, header, find bar, messages with the turn index,
//! composer with attachments and menus, and the option pickers.

use super::features::{AttachKind, EFFORTS, MODES, MenuKind, PopupKind, effort_label, mode_label};
use super::tooltip::tip;
use super::view::{base_name, group_header, group_label, icon_button, round_button};
use super::*;
use crate::{NextMessage, PrevMessage};
use gpui_kit::component::Disableable;
use gpui_kit::component::input::{Escape, Indent, Input, MoveDown, MoveUp, Paste};

/// Width of the reading column; banners, messages and the composer share it.
pub(super) const COLUMN: f32 = 760.;
/// Right padding that leaves room for the turn index strip.
pub(super) const GUTTER: f32 = 44.;

/// Sidebar width; the title strip repeats it so the two read as one column.
const SIDEBAR: f32 = 236.;
/// Height of the row under the title strip (sidebar name, chat title).
const HEADER: f32 = 44.;
/// Width of the Find field in the header, closed and open.
const FIND_W: f32 = 240.;
const FIND_OPEN_W: f32 = 400.;

/// The latest model aliases; everything else is listed under "Other versions".
const ALIASES: &[&str] = &["default", "opus", "sonnet", "fable", "haiku"];

/// Usage for narrow places: name and figure, the bar, then the reset time.
fn usage_compact(w: &clichat_core::usage::Window, name: &'static str, now: i64, c: Palette) -> Div {
    let pct = w.percent.clamp(0., 100.);
    let color = if pct >= 95. {
        c.err
    } else if pct >= 80. {
        c.warn
    } else {
        c.accent
    };
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div().flex().items_center().child(div().flex_1().text_size(px(12.)).text_color(c.ink2).child(name)).child(
                div()
                    .font_family(crate::style::MONO)
                    .text_size(px(11.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(color)
                    .child(format!("{pct:.0}%")),
            ),
        )
        .child(div().h(px(4.)).rounded_full().bg(c.line2).child(div().h_full().rounded_full().w(relative(pct / 100.)).bg(color)))
        .child(div().font_family(crate::style::MONO).text_size(px(10.5)).text_color(c.ink3).child(reset_label(w, now)))
}

/// A folder path compared without case or trailing separators.
fn folder_key(p: &str) -> String {
    p.trim_end_matches(['\\', '/']).replace('/', "\\").to_lowercase()
}

/// Whether `path` lies inside folder `dir` (at any depth).
fn is_inside(path: &str, dir: &str) -> bool {
    let (p, d) = (folder_key(path), folder_key(dir));
    p.len() > d.len() && p.starts_with(&d) && p[d.len()..].starts_with('\\')
}

/// The closest other working folder that contains `dir`.
fn nearest_parent<'a>(dir: &str, dirs: &'a [String]) -> Option<&'a String> {
    dirs.iter().filter(|d| is_inside(dir, d)).max_by_key(|d| d.len())
}

/// "resets in 2h 05m" within a day, else "resets Fri 2:59 AM".
fn reset_label(w: &clichat_core::usage::Window, now: i64) -> String {
    match w.resets_in(now) {
        Some(0) => "resetting now".into(),
        Some(s) if s < 3600 => format!("resets in {}m", (s + 59) / 60),
        Some(s) if s < 86_400 => format!("resets in {}h {:02}m", s / 3600, (s % 3600) / 60),
        Some(_) => {
            let at = jiff::Timestamp::from_second(w.resets_at.unwrap_or(now))
                .ok()
                .map(|t| t.to_zoned_datetime(jiff::tz::TimeZone::system()).strftime("%a %-I:%M %p").to_string())
                .unwrap_or_default();
            format!("resets {at}")
        }
        None if !w.resets.is_empty() => format!("resets {}", w.resets.split('(').next().unwrap_or("").trim()),
        None => String::new(),
    }
}

impl ChatApp {
    fn model_label(&self) -> String {
        self.settings
            .models
            .iter()
            .find(|m| m.value == self.settings.model)
            .map(|m| {
                if m.value == "default" {
                    let real = m.description.split('·').next().unwrap_or("").trim();
                    if real.is_empty() { "Default model".into() } else { format!("{real} (default)") }
                } else {
                    m.display_name.clone()
                }
            })
            .unwrap_or_else(|| if self.settings.model == "default" { "Default model".into() } else { self.settings.model.clone() })
    }

    /* ------------------------------------------------------------ sidebar */

    fn render_sidebar(&self, c: Palette, cx: &mut Context<Self>) -> Div {
        let folder_view = self.settings.folder_view;
        let q = self.session_filter.read(cx).value().to_lowercase();
        let visible: Vec<&SessionInfo> = self
            .sessions
            .iter()
            .filter(|s| {
                q.is_empty()
                    || s.title.to_lowercase().contains(&q)
                    || s.cwd.to_lowercase().contains(&q)
                    || self.content_hits.contains_key(&s.id)
            })
            .collect();

        let mut rows: Vec<AnyElement> = vec![];
        if folder_view {
            rows = self.folder_rows(&visible, !q.trim().is_empty(), c, cx);
        } else {
            let starred: Vec<_> = visible.iter().filter(|s| self.settings.is_starred(&s.id)).collect();
            if !starred.is_empty() {
                rows.push(group_header("Starred", c).into_any_element());
                for s in starred {
                    rows.push(self.session_row(s, c, cx));
                }
            }
            let mut last = String::new();
            for s in visible.iter().filter(|s| !self.settings.is_starred(&s.id)) {
                let g = group_label(s.modified);
                if g != last {
                    rows.push(group_header(&g, c).into_any_element());
                    last = g;
                }
                rows.push(self.session_row(s, c, cx));
            }
        }
        let searching = !q.trim().is_empty() && q.trim().chars().count() >= 2 && self.content_query.to_lowercase() != q.trim();
        let note = if !self.sessions_loaded {
            Some("Reading chat history…")
        } else if rows.is_empty() && searching {
            Some("Searching your chats…")
        } else if rows.is_empty() {
            Some(if !q.is_empty() { "No chats match." } else { "No chats yet." })
        } else {
            None
        };

        let toggle = self.sidebar_toggle(c, cx);
        let footer = self.render_footer(c, cx);
        let folder_count = {
            let mut seen = HashSet::new();
            self.sessions.iter().filter(|s| seen.insert(folder_key(&s.cwd))).count()
        };
        let view_btn = |label: &'static str, count: usize, folders: bool| {
            let active = folder_view == folders;
            div()
                .id(label)
                .flex_1()
                .py(px(3.))
                .rounded(px(6.))
                .text_size(px(12.5))
                .cursor_pointer()
                .when(active, |d| d.bg(c.sheet).text_color(c.ink).font_weight(FontWeight::SEMIBOLD))
                .when(!active, |d| d.text_color(c.ink2))
                .tooltip(tip(if folders { "Chats grouped by working folder" } else { "Every chat, newest first" }, &[]))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.settings.folder_view = folders;
                    this.settings.save();
                    cx.notify();
                }))
                .child(div().flex().justify_center().items_center().gap_1().child(label).when(self.sessions_loaded, |d| {
                    d.child(div().text_size(px(11.)).text_color(c.ink3).font_weight(FontWeight::NORMAL).child(count.to_string()))
                }))
        };
        let views = div().flex().p(px(2.)).rounded(px(8.)).bg(c.hover).child(view_btn("All", self.sessions.len(), false)).child(view_btn(
            "Folders",
            folder_count,
            true,
        ));

        div()
            .w(px(SIDEBAR))
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .gap_2()
            .px_2()
            .pb_2()
            .bg(c.side.opacity(0.92))
            .child(
                div()
                    .h(px(HEADER))
                    .pl_1()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(img("app/logo.png").size(px(22.)).rounded(px(5.)))
                    .child(div().flex_1().font_weight(FontWeight::BOLD).text_size(px(15.)).child("Clichat"))
                    .child(toggle),
            )
            .border_r_1()
            .border_color(c.line2)
            .child(
                div()
                    .id("new-chat")
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_2p5()
                    .py_1p5()
                    .rounded(px(8.))
                    .border_1()
                    .border_color(c.line)
                    .bg(c.sheet)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(13.5))
                    .cursor_pointer()
                    .hover(|d| d.border_color(c.accent).text_color(c.accent))
                    .tooltip(tip("New chat", &["Ctrl", "N"]))
                    .on_click(cx.listener(|this, _, window, cx| this.new_chat(&NewChat, window, cx)))
                    .child(icon("plus", c.ink2))
                    .child("New chat"),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .pl_2()
                    .rounded(px(8.))
                    .bg(c.hover)
                    .child(icon("search", c.ink3).size(px(14.)))
                    .child(div().flex_1().child(Input::new(&self.session_filter).appearance(false).small())),
            )
            .child(views)
            .child(
                div()
                    .id("sessions")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px_0p5()
                    .pb_2()
                    .flex()
                    .flex_col()
                    .when_some(note, |d, n| d.child(div().p_2().text_size(px(12.5)).text_color(c.ink3).child(n)))
                    .children(rows),
            )
            .child(footer)
    }

    /// Working folders as a tree. A folder opens to show the working folders
    /// inside it, then its own chats (newest first).
    fn folder_rows(&self, visible: &[&SessionInfo], searching: bool, c: Palette, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut dirs: Vec<String> = vec![];
        for s in visible {
            let d = s.cwd.trim_end_matches(['\\', '/']).to_string();
            if !d.is_empty() && !dirs.iter().any(|x| folder_key(x) == folder_key(&d)) {
                dirs.push(d);
            }
        }
        dirs.sort_by_key(|d| base_name(d).to_lowercase());
        let mut rows = vec![];
        for root in dirs.iter().filter(|d| nearest_parent(d, &dirs).is_none()) {
            self.folder_node(root, 0, &dirs, visible, searching, &mut rows, c, cx);
        }
        rows
    }

    #[allow(clippy::too_many_arguments)]
    fn folder_node(
        &self,
        dir: &str,
        depth: usize,
        dirs: &[String],
        visible: &[&SessionInfo],
        searching: bool,
        rows: &mut Vec<AnyElement>,
        c: Palette,
        cx: &mut Context<Self>,
    ) {
        let key = folder_key(dir);
        let children: Vec<&String> = dirs.iter().filter(|d| nearest_parent(d, dirs).is_some_and(|p| folder_key(p) == key)).collect();
        let chats: Vec<&SessionInfo> = visible.iter().copied().filter(|s| folder_key(&s.cwd) == key).collect();
        let total = visible.iter().filter(|s| folder_key(&s.cwd) == key || is_inside(&s.cwd, dir)).count();
        let open = searching || self.open_folders.contains(&key);
        let here = folder_key(&self.cwd.display().to_string()) == key;
        let indent = 2. + depth as f32 * 14.;
        let k2 = key.clone();
        rows.push(
            div()
                .id(SharedString::from(format!("dir-{key}")))
                .flex()
                .items_center()
                .gap_1p5()
                .h(px(30.))
                .pl(px(indent))
                .pr_2()
                .rounded(px(7.))
                .cursor_pointer()
                .hover(|d| d.bg(c.side.blend(c.hover)))
                .tooltip(tip(dir.to_string(), &[]))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if !this.open_folders.remove(&k2) {
                        this.open_folders.insert(k2.clone());
                    }
                    cx.notify();
                }))
                .child(icon(if open { "chevron-down" } else { "chevron" }, c.ink3).size(px(13.)))
                .child(icon("folder", if here { c.accent } else { c.ink2 }).size(px(15.)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(13.))
                        .when(here, |d| d.font_weight(FontWeight::SEMIBOLD))
                        .child(base_name(dir)),
                )
                .child(div().text_size(px(11.)).text_color(c.ink3).child(total.to_string()))
                .into_any_element(),
        );
        if !open {
            return;
        }
        for child in children {
            self.folder_node(child, depth + 1, dirs, visible, searching, rows, c, cx);
        }
        for s in chats {
            rows.push(div().pl(px(indent + 14.)).child(self.session_row(s, c, cx)).into_any_element());
        }
    }

    fn sidebar_toggle(&self, c: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        icon_button("toggle-side", "sidebar", c)
            .tooltip(tip(if self.settings.sidebar_hidden { "Show sidebar" } else { "Hide sidebar" }, &["Ctrl", "B"]))
            .on_click(cx.listener(|this, _, w, cx| this.toggle_sidebar(&ToggleSidebar, w, cx)))
    }

    /// Bottom of the sidebar: account and settings, plus the theme switch.
    fn render_footer(&self, c: Palette, cx: &mut Context<Self>) -> Div {
        let dark = self.settings.theme == Some(ThemeChoice::Dark);
        let open = self.popup.as_ref().is_some_and(|p| p.kind == PopupKind::Settings);
        let (name, state) = match &self.auth {
            None => ("Claude Code".to_string(), self.auth_error.clone().unwrap_or_else(|| "Checking sign-in…".to_string())),
            Some(a) if !a.logged_in => ("Claude Code".to_string(), "Not signed in".to_string()),
            Some(a) => {
                let plan = a.plan_label();
                (if plan.is_empty() { "Claude Code".to_string() } else { format!("Claude {plan}") }, "Account and settings".to_string())
            }
        };
        div()
            .flex()
            .items_center()
            .gap_1()
            .pt_2()
            .border_t_1()
            .border_color(c.line2)
            .child(
                div()
                    .id("settings")
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_1p5()
                    .py_1()
                    .rounded(px(8.))
                    .cursor_pointer()
                    .when(open, |d| d.bg(c.hover))
                    .hover(|d| d.bg(c.hover))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, ev: &MouseDownEvent, _, cx| this.open_popup(PopupKind::Settings, ev.position, cx)),
                    )
                    .child(
                        div()
                            .size(px(28.))
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(8.))
                            .bg(c.sheet)
                            .border_1()
                            .border_color(c.line)
                            .child(icon("sliders", c.ink2).size(px(15.))),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).truncate().child(name))
                            .child(div().text_size(px(11.5)).text_color(c.ink3).truncate().child(state)),
                    ),
            )
            .child(
                icon_button("theme", if dark { "sun" } else { "moon" }, c)
                    .tooltip(tip(if dark { "Switch to light theme" } else { "Switch to dark theme" }, &[]))
                    .on_click(cx.listener(|this, _, w, cx| this.toggle_theme(w, cx))),
            )
    }

    /// The strip above everything: three decorative dots on the left, the
    /// window buttons on the right, coloured to continue the sidebar and the
    /// page below it.
    fn render_titlebar(&self, c: Palette) -> impl IntoElement {
        // Purely ornamental: no hover, no clicks, so the strip still drags the window.
        let dot =
            |color: u32| div().size(px(11.)).flex_none().rounded_full().bg(rgb(color)).border_1().border_color(gpui::black().opacity(0.12));
        let dots = div()
            .absolute()
            .top_0()
            .bottom_0()
            .left(px(14.))
            .flex()
            .items_center()
            .gap(px(7.))
            .child(dot(0xFF5F57))
            .child(dot(0xFEBC2E))
            .child(dot(0x28C840));
        gpui_kit::component::TitleBar::new().pl_0().bg(c.paper).border_color(c.line2).child(
            div()
                .relative()
                .h_full()
                .flex_1()
                .when(!self.settings.sidebar_hidden, |d| {
                    d.child(div().w(px(SIDEBAR)).h_full().bg(c.side.opacity(0.92)).border_r_1().border_color(c.line2))
                })
                .child(dots),
        )
    }

    /// One usage window: name, bar, percentage and reset time. Every part has
    /// a fixed width and the figures are monospaced, so nothing shifts as the
    /// countdown ticks.
    fn usage_meter(&self, w: &clichat_core::usage::Window, name: &'static str, now: i64, c: Palette) -> Div {
        let pct = w.percent.clamp(0., 100.);
        let color = if pct >= 95. {
            c.err
        } else if pct >= 80. {
            c.warn
        } else {
            c.accent
        };
        div()
            .flex_1()
            .min_w(px(250.))
            .flex()
            .items_center()
            .gap_2()
            .child(div().w(px(42.)).flex_none().text_size(px(11.)).text_color(c.ink3).child(name))
            .child(
                div()
                    .flex_1()
                    .min_w(px(40.))
                    .h(px(4.))
                    .rounded_full()
                    .bg(c.line2)
                    .child(div().h_full().rounded_full().w(relative(pct / 100.)).bg(color)),
            )
            .child(
                div()
                    .w(px(30.))
                    .flex_none()
                    .flex()
                    .justify_end()
                    .font_family(crate::style::MONO)
                    .text_size(px(11.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(color)
                    .child(format!("{pct:.0}%")),
            )
            .child(
                div()
                    .w(px(124.))
                    .flex_none()
                    .font_family(crate::style::MONO)
                    .text_size(px(10.5))
                    .text_color(c.ink3)
                    .truncate()
                    .child(reset_label(w, now)),
            )
    }

    fn session_row(&self, s: &SessionInfo, c: Palette, cx: &mut Context<Self>) -> AnyElement {
        let active = self.session.id.as_deref() == Some(s.id.as_str());
        let group: SharedString = format!("row-{}", s.id).into();
        let searching = !self.session_filter.read(cx).value().trim().is_empty();
        let snippet = self.content_hits.get(&s.id).filter(|_| searching).cloned();

        if let Some(r) = self.renaming.as_ref().filter(|r| r.id == s.id) {
            return div().px_1().py_0p5().child(Input::new(&r.input).small()).into_any_element();
        }
        if self.confirm_delete.as_deref() == Some(s.id.as_str()) {
            let (project, id) = (s.project.clone(), s.id.clone());
            return div()
                .flex()
                .items_center()
                .gap_1()
                .px_2()
                .py_1()
                .rounded(px(7.))
                .bg(c.err.opacity(0.08))
                .child(div().flex_1().text_size(px(12.5)).text_color(c.err).child("Delete this chat?"))
                .child(
                    Button::new(SharedString::from(format!("del-yes-{}", s.id)))
                        .danger()
                        .xsmall()
                        .label("Delete")
                        .on_click(cx.listener(move |this, _, w, cx| this.delete_session(project.clone(), id.clone(), w, cx))),
                )
                .child(Button::new(SharedString::from(format!("del-no-{}", s.id))).ghost().xsmall().label("Cancel").on_click(cx.listener(
                    |this, _, _, cx| {
                        this.confirm_delete = None;
                        cx.notify();
                    },
                )))
                .into_any_element();
        }

        let info = s.clone();
        let starred = self.settings.is_starred(&s.id);
        let (sid, sid2, sid3) = (s.id.clone(), s.id.clone(), s.id.clone());
        let (project, title) = (s.project.clone(), s.title.clone());
        // No box on hover: only the symbol darkens (red for delete).
        let action = |id: String, name: &'static str, hint: &'static str, color: Hsla, hot: Hsla| {
            let g: SharedString = format!("a-{id}").into();
            div()
                .id(SharedString::from(id))
                .group(g.clone())
                .size(px(22.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .tooltip(tip(hint, &[]))
                .child(icon(name, color).size(px(13.)).group_hover(g, move |s| s.text_color(hot)))
        };
        // The actions float over the title, so they carry the row's own
        // (opaque) background: one continuous highlight.
        let row_bg = if active { c.sheet } else { c.side.blend(c.hover) };
        div()
            .id(SharedString::from(format!("s-{}", s.id)))
            .group(group.clone())
            .relative()
            .flex()
            .items_center()
            .rounded(px(7.))
            .cursor_pointer()
            .when(active, |d| d.bg(c.sheet).border_l_2().border_color(c.accent))
            .when(!active, |d| d.hover(|d| d.bg(row_bg)))
            .tooltip(tip(s.cwd.clone(), &[]))
            .on_click(cx.listener(move |this, _, window, cx| this.open_session(info.clone(), window, cx)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .pl_2()
                    .py(px(4.))
                    .child(div().text_size(px(13.)).text_color(c.ink).truncate().child(s.title.clone()))
                    .child(match snippet {
                        // While searching, the line under the title shows where the words were found.
                        Some(text) => div().text_size(px(11.5)).text_color(c.ink2).truncate().child(text),
                        // Inside the folder tree the folder is already known: show when instead.
                        None => div().text_size(px(11.5)).text_color(c.ink3).truncate().child(if self.settings.folder_view {
                            group_label(s.modified)
                        } else {
                            base_name(&s.cwd)
                        }),
                    }),
            )
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .right_1()
                    .flex()
                    .items_center()
                    .pl_1()
                    .rounded(px(6.))
                    .bg(row_bg)
                    .invisible()
                    .group_hover(group, |d| d.visible())
                    .child(
                        action(
                            format!("star-{sid}"),
                            "star",
                            if starred { "Remove star" } else { "Star" },
                            if starred { c.warn } else { c.ink3 },
                            if starred { c.warn } else { c.ink },
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.toggle_star(&sid, cx);
                        })),
                    )
                    .child(action(format!("ren-{sid2}"), "pencil", "Rename", c.ink3, c.ink).on_click(cx.listener(move |this, _, w, cx| {
                        cx.stop_propagation();
                        this.start_rename(project.clone(), sid2.clone(), title.clone(), w, cx);
                    })))
                    .child(action(format!("del-{sid3}"), "trash", "Delete", c.ink3, c.err).on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.confirm_delete = Some(sid3.clone());
                        cx.notify();
                    }))),
            )
            .into_any_element()
    }

    /* ------------------------------------------------------------- header */

    fn render_header(&self, viewport: Size<Pixels>, c: Palette, cx: &mut Context<Self>) -> Div {
        let hidden = self.settings.sidebar_hidden;
        let renaming_here = self.renaming.as_ref().filter(|r| Some(&r.id) == self.session.id.as_ref());
        let can_rename = self.session.id.is_some() && self.session.project.is_some();
        let title = self.session.title.clone().unwrap_or_else(|| "New chat".into());
        let (project, id, t2) = (self.session.project.clone(), self.session.id.clone(), title.clone());

        // Find keeps one width at any window size and sits against the right
        // edge; the open search box is wider to fit its buttons.
        let main_w = f32::from(viewport.width) - if hidden { 0. } else { SIDEBAR };
        let find_w = if self.find.is_some() { FIND_OPEN_W } else { FIND_W };
        let open_left = (main_w - 12. - find_w).max(8.);
        // The title hugs the left edge, next to the sidebar (or its toggle).
        let title_left = if hidden { 48. } else { 20. };

        let has_items = !self.conv.items.is_empty();
        let title_el = match renaming_here {
            Some(r) => div().max_w(px(460.)).child(Input::new(&r.input).small()).into_any_element(),
            None => div()
                .id("title")
                .font_weight(FontWeight::BOLD)
                .text_size(px(14.))
                .truncate()
                .when(can_rename, |d| {
                    d.cursor_text().tooltip(tip("Click to rename", &[])).on_click(cx.listener(move |this, _, w, cx| {
                        if let (Some(p), Some(i)) = (project.clone(), id.clone()) {
                            this.start_rename(p, i, t2.clone(), w, cx);
                        }
                    }))
                })
                .child(title)
                .into_any_element(),
        };
        div()
            .flex_none()
            .relative()
            .h(px(HEADER))
            .when(hidden, |d| d.child(div().absolute().left_2().top(px((HEADER - 28.) / 2.)).child(self.sidebar_toggle(c, cx))))
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(px(title_left))
                    .right(px((main_w - open_left + 10. + if has_items { 36. } else { 0. }).max(0.)))
                    .flex()
                    .items_center()
                    .child(div().min_w_0().child(title_el)),
            )
            .when(has_items, |d| {
                d.child(
                    div().absolute().top(px((HEADER - 28.) / 2.)).left(px(open_left - 34.)).child(
                        icon_button("export", "download", c)
                            .tooltip(tip("Export chat as Markdown", &[]))
                            .on_click(cx.listener(|this, _, _, cx| this.export_markdown(cx))),
                    ),
                )
            })
            .child(div().absolute().top(px((HEADER - 30.) / 2.)).left(px(open_left)).right(px(12.)).child(self.render_find(c, cx)))
    }

    /* ----------------------------------------------------------- messages */

    /// Find in the header: a quiet field that becomes the search box in place.
    fn render_find(&self, c: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let shell = div()
            .id("find")
            .h(px(30.))
            .w_full()
            .flex()
            .items_center()
            .gap_1p5()
            .pl_2p5()
            .pr_1()
            .rounded(px(8.))
            .border_1()
            .text_size(px(12.5));
        let Some(f) = self.find.as_ref() else {
            let keycap = |k: &'static str| {
                div().px_1().rounded(px(4.)).border_1().border_color(c.line).text_size(px(10.5)).text_color(c.ink3).child(k)
            };
            return shell
                .border_color(c.line2)
                .text_color(c.ink3)
                .cursor_pointer()
                .hover(|d| d.bg(c.sheet).border_color(c.line).text_color(c.ink2))
                .on_click(cx.listener(|this, _, w, cx| this.toggle_find(w, cx)))
                .child(icon("search", c.ink3).size(px(14.)))
                .child(div().flex_1().truncate().child("Find in chat"))
                .child(div().flex().gap_0p5().pr_1().child(keycap("Ctrl")).child(keycap("F")));
        };
        let count = if f.hits.is_empty() {
            if f.input.read(cx).value().is_empty() { String::new() } else { "No matches".into() }
        } else {
            format!("{} of {}", f.cur + 1, f.hits.len())
        };
        shell
            .bg(c.sheet)
            .border_color(c.accent.opacity(0.6))
            .child(icon("search", c.ink3).size(px(14.)))
            .child(div().flex_1().min_w_0().child(Input::new(&f.input).appearance(false).small()))
            .child(div().flex_none().px_1().text_size(px(12.)).text_color(c.ink3).child(count))
            .child(
                icon_button("find-prev", "chevron-up", c)
                    .tooltip(tip("Previous", &["Shift", "Enter"]))
                    .on_click(cx.listener(|this, _, _, cx| this.find_step(-1, cx))),
            )
            .child(
                icon_button("find-next", "chevron-down", c)
                    .tooltip(tip("Next", &["Enter"]))
                    .on_click(cx.listener(|this, _, _, cx| this.find_step(1, cx))),
            )
            .child(
                icon_button("find-close", "x", c)
                    .tooltip(tip("Close", &["Esc"]))
                    .on_click(cx.listener(|this, _, w, cx| this.toggle_find(w, cx))),
            )
    }

    /// Thin strip on the right: one tick per message you sent; click to jump.
    fn render_turn_index(&self, c: Palette, cx: &mut Context<Self>) -> Option<Div> {
        let users: Vec<(usize, String)> = self
            .conv
            .items
            .iter()
            .enumerate()
            .filter_map(|(i, it)| match it {
                Item::User { text, .. } => Some((i, text.lines().next().unwrap_or("").chars().take(90).collect())),
                _ => None,
            })
            .collect();
        if users.len() < 2 {
            return None;
        }
        // The list is virtualised (unseen items have no measured height), so
        // ticks sit by item position, which tracks reading order closely.
        let total = self.conv.items.len().max(2) - 1;
        let top = self.list.logical_scroll_top().item_ix;
        let current = users.iter().rev().find(|(i, _)| *i <= top).map(|(i, _)| *i).unwrap_or(users[0].0);
        Some(
            div()
                .absolute()
                .top_3()
                .bottom_3()
                .right(px(14.))
                .w(px(18.))
                .child(div().absolute().top_0().bottom_0().right(px(8.)).w(px(1.)).bg(c.line2))
                .children(users.into_iter().map(|(ix, text)| {
                    let frac = (ix as f32 / total as f32).clamp(0., 1.);
                    let cur = ix == current;
                    div()
                        .id(("tick", ix))
                        .absolute()
                        .top(relative(frac))
                        .right(px(3.))
                        .w(px(12.))
                        .h(px(8.))
                        .cursor_pointer()
                        .tooltip(tip(if text.is_empty() { "Attachment".to_string() } else { text }, &[]))
                        .on_click(cx.listener(move |this, _, _, cx| this.jump_to(ix, cx)))
                        .child(
                            div()
                                .absolute()
                                .right(px(2.))
                                .top(px(3.))
                                .h(px(if cur { 3. } else { 2. }))
                                .w(px(if cur { 12. } else { 7. }))
                                .rounded(px(2.))
                                .bg(if cur { c.marker } else { c.ink3 }),
                        )
                })),
        )
    }

    /// One row of the virtualised list: the item, centred in the reading column.
    fn render_row(&mut self, ix: usize, cx: &mut Context<Self>) -> AnyElement {
        let c = self.colors();
        let Some(item) = self.conv.items.get(ix) else { return div().into_any_element() };
        let hit = self.find.as_ref().and_then(|f| f.hits.get(f.cur).copied());
        let mark = hit == Some(ix) || self.flash == Some(ix);
        let last = ix + 1 == self.conv.items.len();
        div()
            .w_full()
            .pl_5()
            .pr(px(GUTTER))
            .when(last, |d| d.pb_6())
            .child(
                div()
                    .w_full()
                    .max_w(px(COLUMN))
                    .mx_auto()
                    .when(mark, |d| d.rounded(px(8.)).bg(c.marker.opacity(0.14)))
                    .child(self.render_item(ix, item, c, cx)),
            )
            .into_any_element()
    }

    fn render_messages(&self, c: Palette, cx: &mut Context<Self>) -> Div {
        let body = if self.conv.items.is_empty() {
            div().size_full().pl_5().pr(px(GUTTER)).child(self.render_empty(c, cx)).into_any_element()
        } else {
            list(self.list.clone(), cx.processor(|this, ix: usize, _window, cx| this.render_row(ix, cx))).size_full().into_any_element()
        };
        div().flex_1().min_h_0().relative().child(body).children(self.render_turn_index(c, cx))
    }

    fn render_empty(&self, c: Palette, cx: &mut Context<Self>) -> Div {
        let folder = base_name(&self.cwd.display().to_string());
        let key = |k: &str| {
            div()
                .px_1p5()
                .rounded(px(4.))
                .border_1()
                .border_b_2()
                .border_color(c.line)
                .bg(c.sheet)
                .text_size(px(11.))
                .text_color(c.ink2)
                .child(k.to_string())
        };
        let row = |keys: &[&str], what: &str| {
            div()
                .flex()
                .gap_3()
                .items_center()
                .child(div().w(px(120.)).flex().justify_end().gap_1().children(keys.iter().map(|k| key(k))))
                .child(div().text_color(c.ink2).text_size(px(13.)).child(what.to_string()))
        };
        div()
            .mt(relative(0.14))
            .max_w(px(460.))
            .mx_auto()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .gap_2()
                    .text_size(px(20.))
                    .font_weight(FontWeight::BOLD)
                    .child("Working in")
                    .child(
                        div()
                            .id("empty-folder")
                            .text_color(c.accent)
                            .underline()
                            .cursor_pointer()
                            .tooltip(tip("Change the working folder", &[]))
                            .on_mouse_down(MouseButton::Left, cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                                this.open_popup(PopupKind::Folder, ev.position, cx)
                            }))
                            .child(folder),
                    ),
            )
            .child(div().text_color(c.ink2).mb_3().child(
                "Claude can read, edit and run commands in this folder. Drop files on the message box, type @ to mention a file, or / for commands.",
            ))
            .child(row(&["Enter"], "send, or queue while Claude works"))
            .child(row(&["Ctrl", "Enter"], "send now while Claude works"))
            .child(row(&["Shift", "Enter"], "new line"))
            .child(row(&["Esc"], "stop Claude, or pause auto-continue"))
            .child(row(&["Ctrl", "F"], "find in chat"))
            .child(row(&["Alt", "↑", "↓"], "jump between your messages"))
            .child(row(&["Ctrl", "B"], "hide sidebar"))
    }

    /* ----------------------------------------------------------- composer */

    fn render_menu(&self, c: Palette, cx: &mut Context<Self>) -> Option<Div> {
        let m = self.menu.as_ref()?;
        let note = if m.items.is_empty() {
            Some(match (m.kind, m.loading) {
                (MenuKind::Slash, true) => "Loading commands…",
                (MenuKind::File, true) => "Searching files…",
                (MenuKind::Slash, false) => "No matching commands.",
                (MenuKind::File, false) => "No matching files in this folder.",
            })
        } else {
            None
        };
        Some(
            div()
                .absolute()
                .left_1()
                .right_1()
                .bottom_full()
                .mb_1p5()
                .max_h(px(260.))
                .p_1()
                .rounded(px(10.))
                .bg(c.sheet)
                .border_1()
                .border_color(c.line)
                .shadow_lg()
                .child(
                    div()
                        .id("menu")
                        .max_h(px(250.))
                        .overflow_y_scroll()
                        .when_some(note, |d, n| d.child(div().p_2().text_size(px(12.5)).text_color(c.ink3).child(n)))
                        .children(m.items.iter().enumerate().map(|(i, it)| {
                            let sel = i == m.sel;
                            div()
                                .id(("menu-item", i))
                                .flex()
                                .items_center()
                                .gap_2()
                                .px_2()
                                .py_1()
                                .rounded(px(6.))
                                .cursor_pointer()
                                .when(sel, |d| d.bg(c.tint))
                                .hover(|d| d.bg(c.hover))
                                .on_click(cx.listener(move |this, _, w, cx| this.choose_menu(i, w, cx)))
                                .when_some(it.icon, |d, name| d.child(icon(name, if sel { c.accent } else { c.ink3 }).size(px(14.))))
                                .child(div().flex_none().text_size(px(13.)).child(it.main.clone()))
                                .child(div().flex_1().min_w_0().truncate().text_size(px(12.)).text_color(c.ink3).child(it.sub.clone()))
                        })),
                ),
        )
    }

    fn render_attachments(&self, c: Palette, cx: &mut Context<Self>) -> Option<Div> {
        if self.attachments.is_empty() {
            return None;
        }
        Some(div().flex().flex_wrap().gap_1p5().pb_1p5().children(self.attachments.iter().enumerate().map(|(i, a)| {
            let name = match a.kind {
                AttachKind::Image => "image",
                AttachKind::Folder => "folder",
                AttachKind::File => "file",
            };
            div()
                .id(("att", i))
                .flex()
                .items_center()
                .gap_1p5()
                .h(px(26.))
                .pl_2()
                .pr_0p5()
                .rounded(px(7.))
                .bg(c.hover)
                .text_size(px(12.))
                .tooltip(tip(a.path.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| a.name.clone()), &[]))
                .child(icon(name, c.ink3).size(px(14.)))
                .child(div().max_w(px(200.)).truncate().child(a.name.clone()))
                .child(
                    div()
                        .id(("att-x", i))
                        .size(px(20.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(5.))
                        .cursor_pointer()
                        .hover(|d| d.bg(c.hover))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if i < this.attachments.len() {
                                this.attachments.remove(i);
                            }
                            cx.notify();
                        }))
                        .child(icon("x", c.ink3).size(px(12.))),
                )
        })))
    }

    /// Plan usage under the chips: the 5-hour and weekly limits, each with its reset time.
    fn render_usage(&self, c: Palette) -> Option<Stateful<Div>> {
        if self.usage.windows.is_empty() {
            return None;
        }
        let now = jiff::Timestamp::now().as_second();
        let mut detail = vec![];
        for w in &self.usage.windows {
            let label = match w.label.as_str() {
                "Session" => "5-hour session".to_string(),
                "Week" => "Week (all models)".to_string(),
                other => other.to_string(),
            };
            let resets = if w.resets.is_empty() { String::new() } else { format!(", resets {}", w.resets) };
            detail.push(format!("{label}: {:.0}% used{resets}", w.percent));
        }
        Some(
            div()
                .id("usage")
                .flex()
                .flex_wrap()
                .items_center()
                .gap_x_5()
                .gap_y_1()
                .pt_1()
                .px_0p5()
                .tooltip(tip(detail.join("\n"), &[]))
                .when_some(self.usage.session(), |d, w| d.child(self.usage_meter(w, "5-hour", now, c)))
                .when_some(self.usage.week(), |d, w| d.child(self.usage_meter(w, "Weekly", now, c))),
        )
    }

    /// The terminal's status line, between the chat and the message box:
    /// what Claude is doing, for how long and how many tokens so far, then
    /// the messages waiting their turn.
    fn render_progress(&self, c: Palette, cx: &mut Context<Self>) -> Div {
        let mut col = div().max_w(px(COLUMN)).w_full().mx_auto().flex().flex_col().gap_1().pb(px(10.)); // a little air above the message box
        let background = self.conv.background_summary();
        if self.running {
            let ms = self.turn_started.map(|t| t.elapsed().as_millis() as u64).unwrap_or(0);
            let secs = ms / 1000;
            let took = match secs {
                0..=59 => format!("{secs}s"),
                60..=3599 => format!("{}m {:02}s", secs / 60, secs % 60),
                _ => format!("{}h {:02}m", secs / 3600, (secs % 3600) / 60),
            };
            let tokens = clichat_core::conversation::short_count(self.conv.output_tokens());
            let mut phase = if self.status.is_empty() { "Working".to_string() } else { self.status.clone() };
            // The CLI retries by itself: say when the next try is, like the terminal.
            if let Some(r) = &self.retry {
                let left = r.until.saturating_duration_since(Instant::now()).as_secs();
                phase = if r.max > 0 {
                    format!("{phase} · retrying in {left}s · attempt {} of {}", r.attempt, r.max)
                } else {
                    format!("{phase} · retrying in {left}s")
                };
            }
            // Three dots, one lit at a time: steady motion at the repaint rate.
            let lit = (ms / 250 % 3) as usize;
            let dots = div()
                .flex()
                .items_center()
                .gap(px(3.))
                .flex_none()
                .children((0..3).map(|i| div().size(px(5.)).rounded_full().bg(c.accent.opacity(if i == lit { 1.0 } else { 0.3 }))));
            let key = |k: &str| {
                div()
                    .px_1()
                    .rounded(px(4.))
                    .border_1()
                    .border_color(c.line)
                    .bg(c.sheet)
                    .text_size(px(10.5))
                    .text_color(c.ink3)
                    .child(k.to_string())
            };
            col = col.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_1()
                    .h(px(24.))
                    .child(dots)
                    .child(div().flex_1().min_w_0().truncate().text_size(px(13.)).text_color(c.ink2).child(format!("{phase}…")))
                    .child(div().flex_none().font_family(crate::style::MONO).text_size(px(11.5)).text_color(c.ink3).child(
                        match &background {
                            Some(b) => format!("{took} · ↓ {tokens} tokens · {b} running"),
                            None => format!("{took} · ↓ {tokens} tokens"),
                        },
                    ))
                    .child(
                        div()
                            .flex_none()
                            .flex()
                            .items_center()
                            .gap_1()
                            .text_size(px(11.5))
                            .text_color(c.ink3)
                            .child(key("Esc"))
                            .child("to stop"),
                    ),
            );
        }
        // After the turn: work Claude left running, as the terminal shows it.
        if !self.running
            && let Some(b) = &background
        {
            let names: Vec<String> = self.conv.background_tasks().iter().map(|t| t.description.clone()).filter(|d| !d.is_empty()).collect();
            col = col.child(
                div()
                    .id("background-tasks")
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_1()
                    .h(px(24.))
                    .text_size(px(12.5))
                    .text_color(c.ink3)
                    .when(!names.is_empty(), |d| d.tooltip(tip(names.join("\n"), &[])))
                    .child(icon("terminal", c.ink3).size(px(13.)))
                    .child(format!("{b} still running"))
                    .child(div().flex_1())
                    .child(self.auto_continue_label(c)),
            );
        }
        // Sent with Ctrl+Enter, not read by Claude yet.
        for (_, q) in &self.sent {
            let label = if q.text.is_empty() { q.names.join(", ") } else { q.text.lines().next().unwrap_or("").to_string() };
            col = col.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .pl_2()
                    .pr_2()
                    .h(px(28.))
                    .rounded(px(8.))
                    .bg(c.tint.opacity(0.6))
                    .child(icon("up", c.accent).size(px(13.)))
                    .child(div().flex_none().text_size(px(11.5)).font_weight(FontWeight::SEMIBOLD).text_color(c.accent).child("Sent"))
                    .child(div().flex_1().min_w_0().truncate().text_size(px(12.5)).text_color(c.ink2).child(label))
                    .child(div().flex_none().text_size(px(11.5)).text_color(c.ink3).child("Claude reads it at its next step")),
            );
        }
        for (ix, q) in self.queue.iter().enumerate() {
            let label = if q.text.is_empty() { q.names.join(", ") } else { q.text.lines().next().unwrap_or("").to_string() };
            col = col.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .pl_2()
                    .pr_1()
                    .h(px(28.))
                    .rounded(px(8.))
                    .bg(c.tint.opacity(0.6))
                    .child(icon("history", c.ink3).size(px(13.)))
                    .child(div().flex_none().text_size(px(11.5)).font_weight(FontWeight::SEMIBOLD).text_color(c.ink3).child("Queued"))
                    .child(div().flex_1().min_w_0().truncate().text_size(px(12.5)).text_color(c.ink2).child(label))
                    .child(
                        div()
                            .id(SharedString::from(format!("q-now-{ix}")))
                            .flex_none()
                            .px_2()
                            .h(px(22.))
                            .flex()
                            .items_center()
                            .rounded(px(6.))
                            .text_size(px(12.))
                            .text_color(c.accent)
                            .cursor_pointer()
                            .hover(|d| d.bg(c.hover))
                            .tooltip(tip("Give it to Claude at its next step", &["Ctrl", "Enter"]))
                            .on_click(cx.listener(move |this, _, _, cx| this.send_queued_now(ix, cx)))
                            .child("Send now"),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("q-x-{ix}")))
                            .flex_none()
                            .size(px(22.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(6.))
                            .cursor_pointer()
                            .hover(|d| d.bg(c.hover))
                            .tooltip(tip("Remove from the queue", &[]))
                            .on_click(cx.listener(move |this, _, _, cx| this.unqueue(ix, cx)))
                            .child(icon("x", c.ink3).size(px(13.))),
                    ),
            );
        }
        // After a failed turn: the automatic continue, with a way out.
        if !self.running
            && let Some(r) = &self.resume
        {
            let now = jiff::Timestamp::now().as_second();
            let left = (r.at - now).max(0);
            let countdown = match left {
                0..=59 => format!("{left}s"),
                60..=3599 => format!("{}m {:02}s", left / 60, left % 60),
                _ => format!("{}h {:02}m", left / 3600, (left % 3600) / 60),
            };
            let text = if r.limit {
                let at = jiff::Timestamp::from_second(r.at)
                    .map(|t| t.to_zoned_datetime(jiff::tz::TimeZone::system()).strftime("%-I:%M %p").to_string())
                    .unwrap_or_default();
                format!("Usage limit reached. Continuing at {at} (in {countdown})")
            } else {
                format!("Connection problem. Continuing in {countdown} (attempt {} of {})", r.attempt, RESUME_WAITS.len())
            };
            let link = |id: &'static str, label: &'static str| {
                div()
                    .id(id)
                    .flex_none()
                    .px_2()
                    .h(px(22.))
                    .flex()
                    .items_center()
                    .rounded(px(6.))
                    .text_size(px(12.))
                    .cursor_pointer()
                    .hover(|d| d.bg(c.hover))
                    .child(label)
            };
            col = col.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .pl_2()
                    .pr_1()
                    .h(px(28.))
                    .rounded(px(8.))
                    .bg(c.warn.opacity(0.1))
                    .child(icon("retry", c.warn).size(px(13.)))
                    .child(div().flex_1().min_w_0().truncate().text_size(px(12.5)).text_color(c.ink2).child(text))
                    .child(
                        link("resume-now", "Continue now")
                            .text_color(c.accent)
                            .on_click(cx.listener(|this, _, _, cx| this.continue_now(cx))),
                    )
                    .child(
                        link("resume-cancel", "Cancel")
                            .text_color(c.ink3)
                            .tooltip(tip("Don't continue automatically", &["Esc"]))
                            .on_click(cx.listener(|this, _, _, cx| this.cancel_resume(cx))),
                    ),
            );
        }
        if !self.running && self.queue.is_empty() && self.sent.is_empty() && background.is_none() && self.resume.is_none() {
            return div();
        }
        div().pl_5().pr(px(GUTTER)).flex_none().child(col)
    }

    /// The terminal-style mode note: whether Clichat will keep going by itself.
    fn auto_continue_label(&self, c: Palette) -> Stateful<Div> {
        let (text, color, why) = if self.settings.no_auto_continue {
            ("auto-continue off", c.warn, "Turned off in Settings")
        } else if self.auto_paused {
            ("auto-continue paused (resumes when you send)", c.ink3, "Paused with Esc; your next message turns it back on")
        } else {
            ("auto-continue on (esc to pause)", c.ink3, "Continues by itself when a usage limit resets or the connection comes back")
        };
        div().id("auto-continue-mode").flex_none().text_size(px(11.5)).text_color(color).tooltip(tip(why, &[])).child(text)
    }

    /// Settings' update button: check, then Update / Not now, like a game launcher.
    fn update_row(&self, c: Palette, cx: &mut Context<Self>) -> Div {
        let spin = |id: &'static str| {
            icon("retry", c.accent).size(px(15.)).with_animation(id, Animation::new(Duration::from_millis(900)).repeat(), |s, d| {
                s.with_transformation(Transformation::rotate(percentage(d)))
            })
        };
        let (icon_el, title, sub, busy): (AnyElement, String, String, bool) = match &self.update_ui {
            UpdateUi::Idle => (
                icon("download", c.ink3).size(px(15.)).into_any_element(),
                "Check for updates".into(),
                format!("Version {}", update::VERSION),
                false,
            ),
            UpdateUi::Checking => (spin("upd-check").into_any_element(), "Checking for updates…".into(), String::new(), true),
            UpdateUi::UpToDate => (
                icon("check", c.ok).size(px(15.)).into_any_element(),
                "You're up to date".into(),
                format!("Version {}", update::VERSION),
                false,
            ),
            UpdateUi::Available(v, have) => (
                icon("download", c.accent).size(px(15.)).into_any_element(),
                format!("Version {v} is available"),
                format!("You have {have}"),
                false,
            ),
            UpdateUi::Installing(v) => {
                (spin("upd-install").into_any_element(), format!("Downloading {v}…"), "And checking it".into(), true)
            }
            UpdateUi::Ready(v) => (
                icon("check", c.ok).size(px(15.)).into_any_element(),
                format!("Version {v} is ready"),
                "Restart Clichat to finish updating".into(),
                false,
            ),
            UpdateUi::Failed(_) => (
                icon("alert", c.warn).size(px(15.)).into_any_element(),
                "Couldn't check for updates".into(),
                "Click to try again".into(),
                false,
            ),
        };
        let available = matches!(self.update_ui, UpdateUi::Available(..));
        let ready = matches!(self.update_ui, UpdateUi::Ready(_));
        let clickable = !busy && !available && !ready;
        let tooltip = match &self.update_ui {
            UpdateUi::Failed(why) => Some(why.clone()),
            _ => None,
        };
        let head = div()
            .id("updates")
            .flex()
            .items_start()
            .gap_2p5()
            .px_2()
            .py_1p5()
            .rounded(px(7.))
            .when(clickable, |d| d.cursor_pointer().hover(|d| d.bg(c.hover)))
            .when_some(tooltip, |d, t| d.tooltip(tip(t, &[])))
            .child(div().pt(px(2.)).child(icon_el))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).child(title))
                    .when(!sub.is_empty(), |d| d.child(div().text_size(px(11.5)).text_color(c.ink3).child(sub))),
            )
            .when(clickable, |d| d.on_click(cx.listener(|this, _, _, cx| this.check_update_now(cx))));
        div()
            .flex()
            .flex_col()
            .child(head)
            .when(ready, |d| {
                d.child(
                    div().flex().pl(px(33.)).pb_1p5().child(
                        Button::new("upd-restart")
                            .primary()
                            .xsmall()
                            .label("Restart now")
                            .on_click(cx.listener(|this, _, _, cx| this.restart_to_update(cx))),
                    ),
                )
            })
            .when(available, |d| {
                d.child(
                    div()
                        .flex()
                        .gap_1p5()
                        .pl(px(33.))
                        .pb_1p5()
                        .child(
                            Button::new("upd-now")
                                .primary()
                                .xsmall()
                                .label("Update")
                                .on_click(cx.listener(|this, _, _, cx| this.install_update(cx))),
                        )
                        .child(Button::new("upd-later").ghost().xsmall().label("Not now").on_click(cx.listener(|this, _, _, cx| {
                            this.update_ui = UpdateUi::Idle;
                            cx.notify();
                        }))),
                )
            })
    }

    fn render_composer(&self, c: Palette, cx: &mut Context<Self>) -> Div {
        let folder = base_name(&self.cwd.display().to_string());
        let full = self.cwd.display().to_string();
        let mode = self.settings.permission_mode.clone();
        let warn = mode == "bypassPermissions";
        let chip = |id: &'static str, icon_name: &'static str, label: String, color: Hsla| {
            div()
                .id(id)
                .flex()
                .items_center()
                .gap_1p5()
                .h(px(26.))
                .px_2()
                .rounded(px(7.))
                .text_size(px(12.5))
                .text_color(color)
                .cursor_pointer()
                .hover(|d| d.bg(c.hover).text_color(c.ink))
                .child(icon(icon_name, if color == c.warn { c.warn } else { c.ink3 }).size(px(14.)))
                .child(label)
        };
        // Generous bottom space so tooltips can open below the controls.
        div().pl_5().pr(px(GUTTER)).pb(px(30.)).flex_none().child(
            div()
                .id("composer")
                .relative()
                .max_w(px(COLUMN))
                .w_full()
                .mx_auto()
                .px_3()
                .pt_2()
                .pb_1p5()
                .rounded(px(14.))
                .border_1()
                .border_color(c.line)
                .bg(c.sheet)
                .drag_over::<ExternalPaths>(move |s, _, _, _| s.border_color(c.accent).bg(c.tint))
                .flex()
                .flex_col()
                .gap_1()
                .children(self.render_menu(c, cx))
                .children(self.render_attachments(c, cx))
                .child(Textarea::new(&self.input).appearance(false))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_0p5()
                        .ml(px(-5.))
                        .child(
                            icon_button("attach", "paperclip", c)
                                .tooltip(tip("Attach files or images", &[]))
                                .on_click(cx.listener(|this, _, _, cx| this.pick_files(cx))),
                        )
                        .child(chip("cwd", "folder", folder, c.ink2).tooltip(tip(format!("Working folder: {full}"), &[])).on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, ev: &MouseDownEvent, _, cx| this.open_popup(PopupKind::Folder, ev.position, cx)),
                        ))
                        .child(
                            chip(
                                "mode",
                                MODES.iter().find(|m| m.0 == mode).map_or("shield", |m| m.2),
                                mode_label(&mode).into(),
                                if warn { c.warn } else { c.ink2 },
                            )
                            .tooltip(tip("When Claude asks for permission", &[]))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, ev: &MouseDownEvent, _, cx| this.open_popup(PopupKind::Mode, ev.position, cx)),
                            ),
                        )
                        .child(chip("model", "sparkle", self.model_label(), c.ink2).tooltip(tip("Model that answers", &[])).on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, ev: &MouseDownEvent, _, cx| this.open_popup(PopupKind::Model, ev.position, cx)),
                        ))
                        .child(
                            chip("effort", "zap", format!("Effort: {}", effort_label(&self.settings.effort)), c.ink2)
                                .tooltip(tip("How much Claude thinks before answering", &[]))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, ev: &MouseDownEvent, _, cx| this.open_popup(PopupKind::Effort, ev.position, cx)),
                                ),
                        )
                        .child(div().flex_1())
                        .when(!self.status.is_empty() && !self.running, |d| {
                            d.child(div().pr_1p5().text_size(px(12.)).text_color(c.ink3).child(self.status.clone()))
                        })
                        .child(if self.running {
                            round_button("stop", "stop", c.ink, c.paper)
                                .tooltip(tip("Stop", &["Esc"]))
                                .on_click(cx.listener(|this, _, w, cx| this.stop(&StopClaude, w, cx)))
                        } else {
                            round_button("send", "arrow-up", c.accent, c.on_accent)
                                .tooltip(tip("Send", &["Enter"]))
                                .on_click(cx.listener(|this, _, w, cx| this.send(w, cx)))
                        }),
                )
                .children(self.render_usage(c)),
        )
    }

    /* ------------------------------------------------------------ pickers */

    // One row of a picker: its parts are all different kinds of thing, so a
    // struct would only rename the arguments.
    #[allow(clippy::too_many_arguments)]
    fn option_row(
        &self,
        id: SharedString,
        icon_name: &'static str,
        label: String,
        desc: String,
        selected: bool,
        warn: bool,
        c: Palette,
    ) -> Stateful<Div> {
        div()
            .id(id)
            .flex()
            .items_start()
            .gap_2p5()
            .px_2()
            .py_1p5()
            .rounded(px(7.))
            .cursor_pointer()
            .when(selected, |d| d.bg(c.tint))
            .hover(|d| d.bg(c.hover))
            .child(
                div().pt(px(2.)).child(
                    icon(
                        icon_name,
                        if warn {
                            c.warn
                        } else if selected {
                            c.accent
                        } else {
                            c.ink3
                        },
                    )
                    .size(px(15.)),
                ),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).child(label))
                    .when(!desc.is_empty(), |d| d.child(div().text_size(px(11.5)).text_color(c.ink3).child(desc))),
            )
            .child(div().pt(px(2.)).child(icon("check", c.accent).size(px(14.))).when(!selected, |d| d.invisible()))
    }

    /// `viewport` is the visible frame, which starts at `origin` (on Linux the
    /// window keeps a margin around it for its shadow).
    fn render_popup(&self, origin: Point<Pixels>, viewport: Size<Pixels>, c: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let p = self.popup.as_ref()?;
        let panel = div()
            .id("popup")
            .occlude()
            .w(px(if p.kind == PopupKind::Folder { 340. } else { 300. }))
            .p_1p5()
            .rounded(px(12.))
            .bg(c.sheet)
            .border_1()
            .border_color(c.line)
            .shadow_xl()
            .text_color(c.ink)
            .font_family(crate::style::SANS)
            // Settings grows with its sections: on a short window it scrolls instead of leaving the frame.
            .when(p.kind == PopupKind::Settings, |d| d.max_h(viewport.height - px(110.)).overflow_y_scroll())
            .on_mouse_down_out(cx.listener(|this, _, _, cx| this.close_popup(cx)));
        let title = |t: &'static str| {
            div().px_2().pt_1().pb_0p5().text_size(px(11.5)).font_weight(FontWeight::SEMIBOLD).text_color(c.ink3).child(t)
        };

        let panel = match p.kind {
            PopupKind::Settings => {
                let dark = self.settings.theme == Some(ThemeChoice::Dark);
                let now = jiff::Timestamp::now().as_second();
                let (who, sub, signed_in) = match &self.auth {
                    None => match &self.auth_error {
                        Some(why) => (why.clone(), "Sign-in can't be checked until this is fixed".to_string(), true),
                        None => ("Checking sign-in…".to_string(), String::new(), true),
                    },
                    Some(a) if !a.logged_in => ("Not signed in".to_string(), "Sign in to chat with Claude".to_string(), false),
                    Some(a) => {
                        let plan = a.plan_label();
                        let who = if plan.is_empty() { "Signed in".to_string() } else { format!("Claude {plan} plan") };
                        let sub = a.expires_at_local().map(|t| format!("Sign-in valid until {t}")).unwrap_or_default();
                        (who, sub, true)
                    }
                };
                let version =
                    self.auth.as_ref().map(|a| a.version.replace("(Claude Code)", "").trim().to_string()).filter(|v| !v.is_empty());
                panel
                    .w(px(SIDEBAR - 16.))
                    .child(title("Account"))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2p5()
                            .px_2()
                            .py_1p5()
                            .child(icon("login", c.ink3).size(px(15.)))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).child(who))
                                    .when(!sub.is_empty(), |d| d.child(div().text_size(px(11.5)).text_color(c.ink3).child(sub))),
                            )
                            .when(!signed_in, |d| {
                                d.child(Button::new("settings-sign-in").primary().xsmall().label("Sign in").on_click(cx.listener(
                                    |this, _, w, cx| {
                                        this.popup = None;
                                        this.run_fix(&Fix::SignIn, w, cx);
                                    },
                                )))
                            }),
                    )
                    .when(!self.usage.windows.is_empty(), |d| {
                        d.child(div().mt_1().pt_1p5().border_t_1().border_color(c.line2).child(title("Plan usage"))).child(
                            div()
                                .px_2()
                                .py_1()
                                .flex()
                                .flex_col()
                                .gap_1p5()
                                .when_some(self.usage.session(), |d, w| d.child(usage_compact(w, "5-hour", now, c)))
                                .when_some(self.usage.week(), |d, w| d.child(usage_compact(w, "Weekly", now, c))),
                        )
                    })
                    .child(div().mt_1().pt_1p5().border_t_1().border_color(c.line2).child(title("Notifications")))
                    .child(
                        self.option_row(
                            "notify".into(),
                            "bell",
                            "Notify me".into(),
                            "When Claude finishes or needs you".into(),
                            !self.settings.quiet,
                            false,
                            c,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.settings.quiet = !this.settings.quiet;
                            this.settings.save();
                            cx.notify();
                        })),
                    )
                    .child(div().mt_1().pt_1p5().border_t_1().border_color(c.line2).child(title("Keep going")))
                    .child(
                        self.option_row(
                            "auto-continue".into(),
                            "retry",
                            "Continue automatically".into(),
                            "After a limit or dropped connection".into(),
                            !self.settings.no_auto_continue,
                            false,
                            c,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.settings.no_auto_continue = !this.settings.no_auto_continue;
                            this.settings.save();
                            if this.settings.no_auto_continue {
                                this.resume = None;
                            }
                            cx.notify();
                        })),
                    )
                    .child(div().mt_1().pt_1p5().border_t_1().border_color(c.line2).child(title("Updates")))
                    .child(self.update_row(c, cx))
                    .child(div().mt_1().pt_1p5().border_t_1().border_color(c.line2).child(title("Theme")))
                    .child(
                        self.option_row("theme-light".into(), "sun", "Light".into(), String::new(), !dark, false, c)
                            .on_click(cx.listener(|this, _, w, cx| this.set_theme(false, w, cx))),
                    )
                    .child(
                        self.option_row("theme-dark".into(), "moon", "Dark".into(), String::new(), dark, false, c)
                            .on_click(cx.listener(|this, _, w, cx| this.set_theme(true, w, cx))),
                    )
                    .when_some(version, |d, v| {
                        d.child(
                            div()
                                .mt_1()
                                .px_2()
                                .pt_1p5()
                                .pb_0p5()
                                .border_t_1()
                                .border_color(c.line2)
                                .text_size(px(11.))
                                .text_color(c.ink3)
                                .child(format!("Clichat {} · Claude Code {v}", env!("CARGO_PKG_VERSION"))),
                        )
                    })
            }
            PopupKind::Effort => panel.child(title("Effort")).children(EFFORTS.iter().map(|(value, label, desc)| {
                let v = value.to_string();
                self.option_row(
                    SharedString::from(format!("effort-{label}")),
                    "zap",
                    label.to_string(),
                    desc.to_string(),
                    self.settings.effort == *value,
                    *value == "max",
                    c,
                )
                .on_click(cx.listener(move |this, _, _, cx| this.set_effort(&v, cx)))
            })),
            PopupKind::Mode => panel.child(title("Permissions")).children(MODES.iter().map(|(value, label, icon_name, desc)| {
                let v = value.to_string();
                self.option_row(
                    SharedString::from(format!("mode-{value}")),
                    icon_name,
                    label.to_string(),
                    desc.to_string(),
                    self.settings.permission_mode == *value,
                    *value == "bypassPermissions",
                    c,
                )
                .on_click(cx.listener(move |this, _, _, cx| this.set_mode(&v, cx)))
            })),
            PopupKind::Model => {
                let row = |m: &clichat_core::settings::ModelInfo| {
                    let v = m.value.clone();
                    let label = if m.value == "default" {
                        let real = m.description.split('·').next().unwrap_or("").trim();
                        if real.is_empty() { "Default".to_string() } else { format!("{real} (default)") }
                    } else {
                        m.display_name.clone()
                    };
                    let desc = if m.value == "default" { "Recommended by Claude Code".to_string() } else { m.description.clone() };
                    self.option_row(
                        SharedString::from(format!("model-{}", m.value)),
                        "sparkle",
                        label,
                        desc,
                        self.settings.model == m.value,
                        false,
                        c,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| this.set_model(&v, cx)))
                };
                let models = &self.settings.models;
                let latest: Vec<_> = models.iter().filter(|m| ALIASES.contains(&m.value.as_str())).collect();
                let older: Vec<_> = models.iter().filter(|m| !ALIASES.contains(&m.value.as_str())).collect();
                panel
                    .child(title("Model"))
                    .when(models.is_empty(), |d| {
                        d.child(div().p_2().text_size(px(12.5)).text_color(c.ink3).child("Loading models from Claude Code…"))
                    })
                    .child(div().id("models").max_h(px(360.)).overflow_y_scroll().children(latest.into_iter().map(row)).when(
                        !older.is_empty(),
                        |d| {
                            d.child(div().mt_1().pt_1p5().border_t_1().border_color(c.line2).child(title("Other versions")))
                                .children(older.into_iter().map(row))
                        },
                    ))
            }
            PopupKind::Folder => {
                let browse = p.browse.clone();
                let mut acc = PathBuf::new();
                let crumbs: Vec<(String, PathBuf)> = browse
                    .components()
                    .filter_map(|comp| {
                        use std::path::Component;
                        match comp {
                            // "D:" is its own crumb and opens the drive root.
                            Component::Prefix(p) => {
                                let label = p.as_os_str().to_string_lossy().into_owned();
                                acc.push(format!("{label}{}", std::path::MAIN_SEPARATOR));
                                Some((label, acc.clone()))
                            }
                            // On Linux "/" is a real place to browse; on Windows it follows the drive.
                            Component::RootDir => {
                                acc.push(comp.as_os_str());
                                (!cfg!(windows)).then(|| ("/".to_string(), acc.clone()))
                            }
                            Component::Normal(n) => {
                                acc.push(n);
                                Some((n.to_string_lossy().into_owned(), acc.clone()))
                            }
                            _ => None,
                        }
                    })
                    .collect();
                let n = crumbs.len();
                let crumb_row = div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .px_1()
                    .pt_1()
                    .pb_1p5()
                    .border_b_1()
                    .border_color(c.line2)
                    .text_size(px(12.5))
                    .children(crumbs.into_iter().enumerate().flat_map(|(i, (label, path))| {
                        let last = i + 1 == n;
                        let b = div()
                            .id(("crumb", i))
                            .px_1()
                            .py_0p5()
                            .rounded(px(5.))
                            .cursor_pointer()
                            .hover(|d| d.bg(c.hover))
                            .when(last, |d| d.font_weight(FontWeight::BOLD))
                            .when(!last, |d| d.text_color(c.ink2))
                            .on_click(cx.listener(move |this, _, _, cx| this.browse(path.clone(), cx)))
                            .child(label)
                            .into_any_element();
                        let sep = div().text_color(c.ink3).child("/").into_any_element();
                        if last { vec![b] } else { vec![b, sep] }
                    }));
                let item = |id: SharedString, icon_name: &'static str, label: String, sub: Option<String>| {
                    div()
                        .id(id)
                        .flex()
                        .items_center()
                        .gap_2()
                        .px_2()
                        .py_1()
                        .rounded(px(6.))
                        .cursor_pointer()
                        .hover(|d| d.bg(c.hover))
                        .text_size(px(13.))
                        .child(icon(icon_name, c.ink3).size(px(14.)))
                        .child(div().flex_1().min_w_0().truncate().child(label))
                        .when_some(sub, |d, s| d.child(div().max_w(px(140.)).truncate().text_size(px(11.5)).text_color(c.ink3).child(s)))
                };
                let mut list = div().id("folders").max_h(px(220.)).overflow_y_scroll().py_1();
                match &p.listing {
                    None => list = list.child(div().p_2().text_size(px(12.5)).text_color(c.ink3).child("Opening…")),
                    Some(Err(e)) => list = list.child(div().p_2().text_size(px(12.5)).text_color(c.err).child(e.clone())),
                    Some(Ok(l)) => {
                        if let Some(parent) = l.parent.clone() {
                            list = list.child(
                                item("parent".into(), "up", "Parent folder".into(), None)
                                    .on_click(cx.listener(move |this, _, _, cx| this.browse(PathBuf::from(&parent), cx))),
                            );
                        }
                        if l.dirs.is_empty() {
                            list = list.child(div().p_2().text_size(px(12.5)).text_color(c.ink3).child("No subfolders."));
                        }
                        for (i, d) in l.dirs.iter().enumerate() {
                            let path = browse.join(d);
                            list = list.child(item(SharedString::from(format!("dir-{i}")), "folder", d.clone(), None).on_click(
                                cx.listener(move |this, ev: &ClickEvent, w, cx| {
                                    if ev.click_count() >= 2 {
                                        this.use_folder(path.clone(), w, cx);
                                    } else {
                                        this.browse(path.clone(), cx);
                                    }
                                }),
                            ));
                        }
                    }
                }
                let home = clichat_core::platform::home_dir();
                let at_home = self.cwd == home;
                let home_row = item("default-folder".into(), "home", "Default folder".into(), Some(home.display().to_string()))
                    .when(at_home, |d| d.opacity(0.55).cursor_default())
                    .tooltip(tip(if at_home { "Already in use".to_string() } else { format!("Go back to {}", home.display()) }, &[]))
                    .on_click(cx.listener(move |this, _, w, cx| {
                        if !at_home {
                            this.use_folder(clichat_core::platform::home_dir(), w, cx);
                        }
                    }));
                let recent: Vec<String> = self
                    .recent_folders()
                    .into_iter()
                    .filter(|d| {
                        !d.trim_end_matches(['\\', '/']).eq_ignore_ascii_case(home.display().to_string().trim_end_matches(['\\', '/']))
                    })
                    .collect();
                let use_label =
                    if browse == self.cwd { "In use".to_string() } else { format!("Use {}", base_name(&browse.display().to_string())) };
                let in_use = browse == self.cwd;
                panel
                    .child(crumb_row)
                    .child(list)
                    .child(div().pt_1().border_t_1().border_color(c.line2).child(home_row))
                    .when(!recent.is_empty(), |d| {
                        d.child(div().pt_1p5().border_t_1().border_color(c.line2).child(title("Recent"))).children(
                            recent.into_iter().enumerate().map(|(i, dir)| {
                                let path = PathBuf::from(&dir);
                                let parent = path.parent().map(|p| p.display().to_string());
                                item(SharedString::from(format!("recent-{i}")), "history", base_name(&dir), parent)
                                    .tooltip(tip(dir.clone(), &[]))
                                    .on_click(cx.listener(move |this, _, w, cx| this.use_folder(path.clone(), w, cx)))
                            }),
                        )
                    })
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .gap_1p5()
                            .pt_1p5()
                            .mt_1()
                            .border_t_1()
                            .border_color(c.line2)
                            .child(Button::new("browse").ghost().small().label("Browse…").on_click(cx.listener(|this, _, _, cx| {
                                this.popup = None;
                                this.choose_folder(cx);
                            })))
                            .child(
                                Button::new("use-folder")
                                    .primary()
                                    .small()
                                    .label(use_label)
                                    .disabled(in_use)
                                    .on_click(cx.listener(move |this, _, w, cx| this.use_folder(browse.clone(), w, cx))),
                            ),
                    )
            }
        };
        // Settings has a fixed place: over the sidebar footer, inset evenly.
        if p.kind == PopupKind::Settings {
            return Some(
                deferred(
                    anchored()
                        .position(point(origin.x + px(8.), origin.y + viewport.height - px(58.)))
                        .anchor(Anchor::BottomLeft)
                        .child(panel),
                )
                .with_priority(1)
                .into_any_element(),
            );
        }
        Some(
            deferred(
                anchored()
                    .position(point(p.at.x - px(8.), p.at.y - px(22.)))
                    .anchor(Anchor::BottomLeft)
                    .snap_to_window_with_margin(px(8.))
                    .child(div().mb_2().child(panel)),
            )
            .with_priority(1)
            .into_any_element(),
        )
    }
}

impl Render for ChatApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_list();
        let c = self.colors();
        // The visible frame: on Linux the window keeps a margin for its shadow
        // (zero on Windows), which fixed positions must leave out.
        let pad = gpui_kit::component::window_paddings(window);
        let vp = window.viewport_size();
        let frame = size(vp.width - pad.left - pad.right, vp.height - pad.top - pad.bottom);
        div()
            .key_context("ChatApp")
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::new_chat))
            .on_action(cx.listener(Self::toggle_sidebar))
            .on_action(cx.listener(|this, _: &StopClaude, w, cx| {
                this.escape(w, cx);
            }))
            .on_action(cx.listener(Self::find))
            .on_action(cx.listener(|this, _: &PrevMessage, _, cx| this.jump_message(-1, cx)))
            .on_action(cx.listener(|this, _: &NextMessage, _, cx| this.jump_message(1, cx)))
            // Captured before the text box sees them, so menus and pickers win.
            .capture_action(cx.listener(|this, _: &Escape, w, cx| {
                if this.escape(w, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|this, _: &MoveUp, _, cx| {
                if this.move_menu(-1, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|this, _: &MoveDown, _, cx| {
                if this.move_menu(1, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|this, _: &Indent, w, cx| {
                if let Some(ix) = this.menu.as_ref().filter(|m| !m.items.is_empty()).map(|m| m.sel) {
                    this.choose_menu(ix, w, cx);
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|this, _: &Paste, _, cx| {
                if this.paste_attachments(cx) {
                    cx.stop_propagation();
                }
            }))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                for p in paths.paths() {
                    this.attach_path(p.clone());
                }
                cx.notify();
            }))
            .size_full()
            .flex()
            .flex_col()
            .font_family(crate::style::SANS)
            .text_size(px(14.))
            .text_color(c.ink)
            .child(self.render_titlebar(c))
            .child(
                div().flex_1().min_h_0().flex().when(!self.settings.sidebar_hidden, |d| d.child(self.render_sidebar(c, cx))).child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .flex()
                        .flex_col()
                        .bg(c.paper)
                        .child(self.render_header(frame, c, cx))
                        .child(self.render_banners(c, cx))
                        .child(self.render_messages(c, cx))
                        .child(self.render_progress(c, cx))
                        .child(self.render_composer(c, cx)),
                ),
            )
            .children(self.render_popup(point(pad.left, pad.top), frame, c, cx))
    }
}
