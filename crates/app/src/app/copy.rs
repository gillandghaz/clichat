// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 gillandghaz and Clichat contributors

//! Copy buttons that turn into a check mark for a moment after copying.
//! One app-wide "last copied" key drives the check, so any button (message,
//! reply, code block) can show it without owning state.

use super::tooltip::tip;
use crate::style::{Palette, icon};
use gpui_kit::prelude::*;
use gpui_kit::*;
use std::time::Duration;

#[derive(Default)]
struct Copied(Option<SharedString>);
impl Global for Copied {}

fn is_copied(key: &str, cx: &App) -> bool {
    cx.try_global::<Copied>().and_then(|c| c.0.as_ref()).is_some_and(|k| k == key)
}

/// Writes `text` to the clipboard and shows the check on button `key` for 1.5 s.
pub fn copy(key: SharedString, text: String, cx: &mut App) {
    cx.write_to_clipboard(ClipboardItem::new_string(text));
    cx.set_global(Copied(Some(key.clone())));
    cx.refresh_windows();
    cx.spawn(async move |cx| {
        cx.background_executor().timer(Duration::from_millis(1500)).await;
        cx.update(|cx| {
            if is_copied(&key, cx) {
                cx.set_global(Copied(None));
                cx.refresh_windows();
            }
        });
    })
    .detach();
}

/// Square icon button used under messages and replies.
pub fn copy_button(key: impl Into<SharedString>, text: String, hint: &'static str, c: Palette, cx: &App) -> Stateful<Div> {
    let key: SharedString = key.into();
    let done = is_copied(&key, cx);
    div()
        .id(ElementId::Name(key.clone()))
        .size(px(24.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(6.))
        .cursor_pointer()
        .hover(|d| d.bg(c.hover))
        .tooltip(tip(if done { "Copied" } else { hint }, &[]))
        .on_click(move |_, _, cx| copy(key.clone(), text.clone(), cx))
        .child(icon(if done { "check" } else { "copy" }, if done { c.ok } else { c.ink3 }).size(px(14.)))
}

/// "Copy" pill in the corner of a code block, like Claude and ChatGPT.
pub fn code_copy_button(code: SharedString, lang: Option<SharedString>, c: Palette, cx: &App) -> Stateful<Div> {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    code.hash(&mut h);
    let key: SharedString = format!("code-{:x}", h.finish()).into();
    let done = is_copied(&key, cx);
    div()
        .id(ElementId::Name(key.clone()))
        .flex()
        .items_center()
        .gap_1()
        .px_1p5()
        .py_0p5()
        .rounded(px(5.))
        .bg(c.sheet)
        .border_1()
        .border_color(c.line2)
        .text_size(px(11.5))
        .text_color(if done { c.ok } else { c.ink3 })
        .cursor_pointer()
        .hover(|d| d.text_color(c.ink).border_color(c.line))
        .on_click(move |_, _, cx| copy(key.clone(), code.to_string(), cx))
        .when_some(lang.filter(|l| !l.is_empty() && !done), |d, l| {
            d.child(div().text_color(c.ink3).child(l)).child(div().w(px(1.)).h(px(10.)).bg(c.line))
        })
        .child(icon(if done { "check" } else { "copy" }, if done { c.ok } else { c.ink3 }).size(px(12.)))
        .child(if done { "Copied" } else { "Copy" })
}
