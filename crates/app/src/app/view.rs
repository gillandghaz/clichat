// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 gillandghaz and Clichat contributors

//! Drawing the main window: sidebar, header, banners, messages, composer.

use super::copy::copy_button;
use super::tooltip::tip;
use super::*;

pub(super) fn group_label(ms: u64) -> String {
    let Ok(t) = jiff::Timestamp::from_millisecond(ms as i64) else { return "Older".into() };
    let tz = jiff::tz::TimeZone::system();
    let today = jiff::Timestamp::now().to_zoned_datetime(tz.clone()).date();
    let days = (today - t.to_zoned_datetime(tz).date()).get_days();
    match days {
        0 => "Today".into(),
        1 => "Yesterday".into(),
        2..=7 => "Last week".into(),
        8..=30 => "Last 30 days".into(),
        _ => "Older".into(),
    }
}

pub(super) fn base_name(p: &str) -> String {
    p.trim_end_matches(['\\', '/']).rsplit(['\\', '/']).next().unwrap_or(p).to_string()
}

impl ChatApp {
    pub(super) fn render_banners(&self, c: Palette, cx: &mut Context<Self>) -> Div {
        // Same side padding and column as the messages, so banners line up with the chat.
        div().flex().flex_col().gap_1().pl_5().pr(px(super::layout::GUTTER)).children(self.banners.iter().map(|b| {
            let tint = if b.bad { c.err } else { c.warn };
            let key = b.key;
            let text = b.text.clone();
            div()
                .flex()
                .items_center()
                .gap_2()
                .max_w(px(super::layout::COLUMN))
                .w_full()
                .mx_auto()
                .py_1p5()
                .pl_3()
                .pr_1p5()
                .rounded(px(9.))
                .bg(tint.opacity(0.1))
                .border_l_3()
                .border_color(tint)
                .text_size(px(13.))
                .child(icon(b.icon, tint))
                .child(div().flex_1().min_w_0().child(b.text.clone()))
                .children(
                    b.fixes
                        .iter()
                        .cloned()
                        .enumerate()
                        .map(|(i, f)| fix_button(f, SharedString::from(format!("bf-{}-{i}", b.key)), i == 0, cx)),
                )
                .child(icon_button(key, "x", c).tooltip(super::tooltip::tip("Dismiss", &[])).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.dismissed.insert(format!("{key}:{text}"));
                        this.clear_banner(key);
                        cx.notify();
                    },
                )))
        }))
    }

    pub(super) fn render_item(&self, ix: usize, item: &Item, c: Palette, cx: &mut Context<Self>) -> AnyElement {
        match item {
            Item::User { text, attachments, images } => {
                let copy = text.clone();
                let mut extra = vec![];
                if *images > 0 {
                    extra.push(format!("{images} image{}", if *images == 1 { "" } else { "s" }));
                }
                extra.extend(attachments.iter().cloned());
                div()
                    .id(("user", ix))
                    .group("user")
                    .mt_5()
                    .flex()
                    .flex_col()
                    .items_end()
                    .child(
                        div()
                            .max_w(relative(0.82))
                            .px_3()
                            .py_2()
                            .rounded_tl(px(14.))
                            .rounded_tr(px(14.))
                            .rounded_bl(px(14.))
                            .rounded_br(px(4.))
                            .bg(c.tint)
                            .border_1()
                            .border_color(c.accent.opacity(0.16))
                            .when(!extra.is_empty(), |d| {
                                d.child(div().text_size(px(12.)).text_color(c.ink2).mb_1().child(extra.join(" · ")))
                            })
                            .child(text.clone()),
                    )
                    .child(div().invisible().group_hover("user", |d| d.visible()).child(copy_button(
                        format!("cu-{ix}"),
                        copy,
                        "Copy message",
                        c,
                        cx,
                    )))
                    .into_any_element()
            }
            Item::Assistant { text, done, .. } => div()
                .mt_2()
                .max_w(px(640.))
                .child(markdown(("md", ix), text.clone(), c))
                .when(!*done, |d| d.child(div().w(px(7.)).h(px(15.)).bg(c.accent)))
                .into_any_element(),
            Item::Activity(tools) => div()
                .my_1p5()
                .pl_2p5()
                .border_l_2()
                .border_color(c.line)
                .max_w(px(640.))
                .flex()
                .flex_col()
                .children(tools.iter().map(|t| self.render_tool(t, c, cx)))
                .into_any_element(),
            Item::Permission(p) => self.render_permission(ix, p, c, cx),
            Item::Error(e) => self.render_error(ix, e, c, cx),
            Item::Notice(t) => div().my_2().text_size(px(12.5)).text_color(c.ink3).child(t.clone()).into_any_element(),
            Item::Divider(t) => div()
                .mt_5()
                .mb_1()
                .flex()
                .items_center()
                .gap_2()
                .text_size(px(11.5))
                .text_color(c.ink3)
                .child(div().flex_1().h(px(1.)).bg(c.line))
                .child(t.clone())
                .child(div().flex_1().h(px(1.)).bg(c.line))
                .into_any_element(),
            Item::TurnEnd { copy, meta } => div()
                .flex()
                .items_center()
                .gap_1()
                .mb_1()
                .ml(px(-5.))
                .when(!copy.is_empty(), |d| d.child(copy_button(format!("ct-{ix}"), copy.clone(), "Copy reply", c, cx)))
                .child(div().flex().gap_2p5().ml_1().text_size(px(11.5)).text_color(c.ink3).children(meta.iter().cloned()))
                .into_any_element(),
        }
    }

    fn render_tool(&self, t: &ToolCall, c: Palette, cx: &mut Context<Self>) -> Div {
        let open = self.expanded_tools.contains(&t.id);
        let id = t.id.clone();
        let state_color = match &t.result {
            None => c.ink3.opacity(0.4),
            Some((_, true)) => c.err,
            Some((_, false)) => c.ok,
        };
        let brief = tool_brief(&t.name, &t.input);
        // Tools that touch one file (Read, Edit, Write …) link to it.
        let file = ["file_path", "notebook_path", "path"]
            .iter()
            .find_map(|k| t.input[*k].as_str())
            .map(|p| {
                let p = std::path::PathBuf::from(p);
                if p.is_absolute() { p } else { self.cwd.join(p) }
            })
            .filter(|p| p.is_file());
        let row_group: SharedString = format!("toolrow-{}", t.id).into();
        // A row shown as soon as the call starts has no input yet.
        let brief_line = if t.input.is_null() && t.result.is_none() {
            "Preparing…".to_string()
        } else {
            brief.lines().next().unwrap_or("").to_string()
        };
        // The CLI reports progress only for long-running tools; otherwise count from when the row appeared.
        let running_for = if t.result.is_none() && self.running {
            let local = self.tool_seen.borrow_mut().entry(t.id.clone()).or_insert_with(Instant::now).elapsed().as_secs();
            Some(t.elapsed.unwrap_or(0).max(local)).filter(|&s| s > 0)
        } else {
            None
        };
        let brief_el = match file.clone() {
            Some(path) => {
                let (p1, p2) = (path.clone(), path.clone());
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(
                        div()
                            .id(SharedString::from(format!("open-{}", t.id)))
                            .min_w_0()
                            .truncate()
                            .font_family(crate::style::MONO)
                            .text_size(px(11.5))
                            .text_color(c.ink3)
                            .cursor_pointer()
                            .hover(|d| d.text_color(c.accent).underline())
                            .tooltip(tip(format!("Open {}", p1.display()), &[]))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                if let Err(e) = platform::open_path(&p1) {
                                    this.conv.push(Item::Notice(e));
                                    cx.notify();
                                }
                            }))
                            .child(brief_line),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("reveal-{}", t.id)))
                            .flex_none()
                            .invisible()
                            .group_hover(row_group.clone(), |d| d.visible())
                            .cursor_pointer()
                            .tooltip(tip("Show in folder", &[]))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                if let Err(e) = platform::reveal_path(&p2) {
                                    this.conv.push(Item::Notice(e));
                                    cx.notify();
                                }
                            }))
                            .child(icon("folder", c.ink3).size(px(13.))),
                    )
                    .into_any_element()
            }
            None => div()
                .flex_1()
                .min_w_0()
                .truncate()
                .font_family(crate::style::MONO)
                .text_size(px(11.5))
                .text_color(c.ink3)
                .child(brief_line)
                .into_any_element(),
        };
        div()
            .flex()
            .flex_col()
            .child(
                div()
                    .id(SharedString::from(format!("tool-{}", t.id)))
                    .group(row_group)
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .px_1()
                    .py(px(2.))
                    .rounded(px(5.))
                    .cursor_pointer()
                    .hover(|d| d.bg(c.hover))
                    .text_size(px(13.))
                    .child(icon(if open { "chevron-down" } else { "chevron" }, c.ink3).size(px(14.)))
                    .child(icon(tool_icon(&t.name), c.ink3).size(px(14.)))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(t.name.clone()))
                    .child(brief_el)
                    .when_some(running_for, |d, s| {
                        d.child(
                            div().flex_none().font_family(crate::style::MONO).text_size(px(11.)).text_color(c.ink3).child(format!("{s}s")),
                        )
                    })
                    .child(div().size(px(7.)).rounded_full().bg(state_color))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.expanded_tools.remove(&id) {
                            this.expanded_tools.insert(id.clone());
                        }
                        this.list.remeasure();
                        cx.notify();
                    })),
            )
            .when(open, |d| {
                let input = if let Some(cmd) = t.input["command"].as_str() {
                    cmd.to_string()
                } else {
                    serde_json::to_string_pretty(&t.input).unwrap_or_default()
                };
                d.child(
                    div()
                        .pl_5()
                        .pb_2()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(code_box(input, c))
                        .when_some(t.result.clone(), |d, (text, err)| {
                            d.child(div().text_size(px(11.5)).text_color(c.ink3).child(if err { "Failed" } else { "Result" }))
                                .child(code_box(if text.is_empty() { "(empty)".into() } else { text }, c))
                        })
                        .children(t.sub.iter().map(|s| div().text_size(px(12.)).text_color(c.ink3).truncate().child(s.clone()))),
                )
            })
    }

    fn render_permission(&self, ix: usize, p: &Permission, c: Palette, cx: &mut Context<Self>) -> AnyElement {
        if let Some(done) = &p.answered {
            return div()
                .my_1()
                .pl_2p5()
                .border_l_2()
                .border_color(c.line)
                .text_size(px(12.5))
                .text_color(c.ink3)
                .truncate()
                .child(done.clone())
                .into_any_element();
        }
        let (title, icon_name) = match p.kind {
            PermissionKind::Plan => ("Plan ready. Run it?".to_string(), "plan"),
            PermissionKind::Question => ("Claude has a question".to_string(), "help"),
            PermissionKind::Tool => (format!("Allow {}?", p.tool), "shield"),
        };
        let body: AnyElement = match p.kind {
            PermissionKind::Plan => markdown(("plan", ix), p.input["plan"].as_str().unwrap_or("").to_string(), c).into_any_element(),
            _ => code_box(
                p.input["command"]
                    .as_str()
                    .map(String::from)
                    .or_else(|| p.input["content"].as_str().map(|s| s.chars().take(4000).collect()))
                    .unwrap_or_else(|| serde_json::to_string_pretty(&p.input).unwrap_or_default()),
                c,
            )
            .into_any_element(),
        };
        let rid = p.request_id.clone();
        let (r1, r2, r3) = (rid.clone(), rid.clone(), rid);
        let has_always = p.suggestions.is_some();
        let plan = p.kind == PermissionKind::Plan;
        div()
            .my_2p5()
            .max_w(px(640.))
            .p_3()
            .rounded(px(9.))
            .bg(c.sheet)
            .border_1()
            .border_color(c.line)
            .border_l_3()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().flex().items_center().gap_2().font_weight(FontWeight::BOLD).child(icon(icon_name, c.warn)).child(title))
            .when_some(p.description.clone().filter(|d| !tool_brief(&p.tool, &p.input).contains(d.as_str())), |d, desc| {
                d.child(div().text_size(px(13.)).text_color(c.ink2).child(desc))
            })
            .child(body)
            .child(
                div()
                    .flex()
                    .gap_1p5()
                    .child(
                        Button::new(("allow", ix))
                            .primary()
                            .small()
                            .label(if plan { "Run the plan" } else { "Allow" })
                            .on_click(cx.listener(move |this, _, _, cx| this.answer_permission(&r1, true, false, cx))),
                    )
                    .when(has_always, |d| {
                        d.child(
                            Button::new(("always", ix))
                                .outline()
                                .small()
                                .label(if plan { "Run and allow all edits" } else { "Allow for this chat" })
                                .on_click(cx.listener(move |this, _, _, cx| this.answer_permission(&r2, true, true, cx))),
                        )
                    })
                    .child(
                        Button::new(("deny", ix))
                            .ghost()
                            .small()
                            .label(if plan { "Revise the plan" } else { "Deny" })
                            .on_click(cx.listener(move |this, _, _, cx| this.answer_permission(&r3, false, false, cx))),
                    ),
            )
            .into_any_element()
    }

    fn render_error(&self, ix: usize, e: &Explained, c: Palette, cx: &mut Context<Self>) -> AnyElement {
        let detail = e.detail.clone();
        div()
            .my_2p5()
            .max_w(px(640.))
            .p_3()
            .rounded(px(9.))
            .bg(c.err.opacity(0.07))
            .border_1()
            .border_color(c.err.opacity(0.3))
            .flex()
            .flex_col()
            .gap_1p5()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .font_weight(FontWeight::BOLD)
                    .text_color(c.err)
                    .child(icon("alert", c.err))
                    .child(e.title.clone()),
            )
            .child(div().text_color(c.ink2).child(e.body.clone()))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .text_color(c.ink2)
                    .text_size(px(13.))
                    .children(e.steps.iter().enumerate().map(|(i, s)| format!("{}. {s}", i + 1))),
            )
            .child(
                div()
                    .flex()
                    .gap_1p5()
                    .mt_1()
                    .children(
                        e.fixes
                            .iter()
                            .cloned()
                            .enumerate()
                            .map(|(i, f)| fix_button(f, SharedString::from(format!("ef-{ix}-{i}")), i == 0, cx)),
                    )
                    .when(!detail.trim().is_empty(), |d| {
                        d.child(
                            Button::new(("copy-detail", ix))
                                .ghost()
                                .small()
                                .label("Copy details")
                                .on_click(move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(detail.clone()))),
                        )
                    }),
            )
            .when(!e.detail.trim().is_empty(), |d| d.child(code_box(e.detail.chars().take(2000).collect(), c)))
            .into_any_element()
    }
}

pub(super) fn group_header(label: &str, c: Palette) -> Div {
    div().px_2().pt_3().pb_1().text_size(px(11.5)).font_weight(FontWeight::SEMIBOLD).text_color(c.ink3).child(label.to_string())
}

pub(super) fn icon_button(id: &'static str, name: &'static str, c: Palette) -> Stateful<Div> {
    div()
        .id(id)
        // Claim the press: inside the title bar an unclaimed press becomes a window drag
        // on the slightest motion and Windows swallows the click.
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
        .size(px(28.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(7.))
        .cursor_pointer()
        .hover(|d| d.bg(c.hover))
        .child(icon(name, c.ink3))
}

pub(super) fn round_button(id: &'static str, name: &'static str, bg: Hsla, fg: Hsla) -> Stateful<Div> {
    div()
        .id(id)
        .size(px(28.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(bg)
        .cursor_pointer()
        .child(icon(name, fg).size(px(15.)))
}

thread_local! {
    /// Scroll positions of the code boxes, keyed by their text, so a box keeps
    /// its place across frames.
    static BOX_SCROLL: std::cell::RefCell<std::collections::HashMap<u64, ScrollHandle>> = Default::default();
}

/// Monospace box for tool input and output: capped in height, scrolled on its
/// own with a scrollbar. While its text overflows, the wheel scrolls the box
/// and the page stays put.
pub(super) fn code_box(text: String, c: Palette) -> Stateful<Div> {
    use gpui_kit::component::scroll::ScrollableElement as _;
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut h);
    let key = h.finish();
    let handle = BOX_SCROLL.with(|m| {
        let mut m = m.borrow_mut();
        if m.len() > 400 {
            m.clear();
        }
        m.entry(key).or_insert_with(ScrollHandle::new).clone()
    });
    let guard = handle.clone();
    div()
        .id(ElementId::Name(format!("boxwrap-{key:x}").into()))
        .relative()
        .rounded(px(6.))
        .bg(c.sheet)
        .border_1()
        .border_color(c.line2)
        // Registered on the wrapper, so it runs after the inner box has scrolled
        // and before the chat list sees the event.
        .on_scroll(move |_, _, cx| {
            if guard.max_offset().y > px(0.) {
                cx.stop_propagation();
            }
        })
        .child(
            div()
                .id(ElementId::Name(format!("box-{key:x}").into()))
                .max_h(px(300.))
                .overflow_y_scroll()
                .track_scroll(&handle)
                .px_2p5()
                .py_1p5()
                .pr_4()
                .font_family(crate::style::MONO)
                .text_size(px(11.5))
                .child(text),
        )
        // On the still wrapper, not the scrolled box: an overlay inside the box
        // would move with the text and leave the thumb behind.
        .vertical_scrollbar(&handle)
}

/// Selectable markdown with a "Copy" pill on every code block.
pub(super) fn markdown(id: impl Into<ElementId>, text: String, c: Palette) -> TextView {
    TextView::markdown(id, text)
        .selectable(true)
        .code_block_actions(move |block, _, cx| super::copy::code_copy_button(block.code(), block.lang(), c, cx))
}

pub(super) fn fix_button(f: Fix, id: SharedString, primary: bool, cx: &mut Context<ChatApp>) -> Button {
    let label: SharedString = match &f {
        Fix::Retry => "Try again".into(),
        Fix::SignIn => "Sign in".into(),
        Fix::CheckAgain => "Check again".into(),
        Fix::NewChat => "New chat".into(),
        Fix::Compact => "Compact chat".into(),
        Fix::UseDefaultModel => "Use default model".into(),
        Fix::ChooseFolder => "Choose folder".into(),
        Fix::OpenUrl { label, .. } => (*label).into(),
        Fix::Update => "Update".into(),
        Fix::RestartToUpdate => "Restart now".into(),
        Fix::ReleaseNotes => "What's new".into(),
        Fix::SkipUpdate => "Skip this version".into(),
    };
    let b = Button::new(id).small().label(label);
    let b = if primary { b.primary() } else { b.outline() };
    b.on_click(cx.listener(move |this, _, window, cx| this.run_fix(&f, window, cx)))
}
