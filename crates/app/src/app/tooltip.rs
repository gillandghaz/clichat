// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 gillandghaz and Clichat contributors

//! Themed tooltips with optional keyboard shortcuts (never the plain system tooltip).

use crate::style::{Palette, palette};
use gpui_kit::prelude::*;
use gpui_kit::*;

/// Whether the active theme is dark (tooltip builders have no access to the app state).
fn dark(cx: &App) -> bool {
    gpui_kit::component::theme::Theme::global(cx).is_dark()
}

pub struct Tip {
    text: SharedString,
    keys: Vec<SharedString>,
    c: Palette,
}

impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let c = self.c;
        // Multi-line tips are details (times, paths): each line stays whole.
        if self.text.contains('\n') {
            return div()
                .flex()
                .flex_col()
                .gap_0p5()
                .px_2p5()
                .py_1p5()
                .rounded(px(7.))
                .bg(c.ink)
                .text_color(c.paper)
                .text_size(px(12.5))
                .shadow_md()
                .children(self.text.lines().map(|l| div().whitespace_nowrap().child(l.to_string())));
        }
        div()
            .flex()
            .items_center()
            .gap_2()
            .max_w(px(320.))
            .px_2()
            .py_1()
            .rounded(px(7.))
            .bg(c.ink)
            .text_color(c.paper)
            .text_size(px(12.5))
            .shadow_md()
            .child(div().flex_1().min_w_0().child(self.text.clone()))
            .children(self.keys.iter().map(|k| {
                div()
                    .px_1()
                    .rounded(px(4.))
                    .border_1()
                    .border_color(c.paper.opacity(0.3))
                    .text_size(px(11.))
                    .text_color(c.paper.opacity(0.75))
                    .child(k.clone())
            }))
    }
}

/// Builder for `.tooltip(...)`: `tip("Send", &["Enter"])`.
pub fn tip(text: impl Into<SharedString>, keys: &[&str]) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text: SharedString = text.into();
    let keys: Vec<SharedString> = keys.iter().map(|k| SharedString::from(k.to_string())).collect();
    move |_, cx| {
        let c: Palette = palette(dark(cx));
        let (text, keys) = (text.clone(), keys.clone());
        cx.new(|_| Tip { text, keys, c }).into()
    }
}
