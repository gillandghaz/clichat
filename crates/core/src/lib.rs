// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 gillandghaz and Clichat contributors

//! UI-independent logic for Clichat, shared by the app and the installer.
//!
//! - [`cli`]: the `claude` CLI process and the stream-json protocol
//! - [`conversation`]: stream-json events → the items a chat view draws
//! - [`sessions`]: session history in `~/.claude/projects`
//! - [`fsnav`]: folders, @-mention file search, image attachments
//! - [`auth`]: sign-in and plan check
//! - [`errors`]: turning every failure into a clear explanation
//! - [`platform`]: everything that differs between Windows and Linux
//! - [`settings`]: the app's own preferences
//! - [`update`]: checking for and fetching a newer release, verified
//! - [`usage`]: plan usage (5-hour and weekly limits)

pub mod auth;
pub mod cli;
pub mod conversation;
pub mod errors;
pub mod fsnav;
pub mod platform;
pub mod sessions;
pub mod settings;
pub mod update;
pub mod usage;
