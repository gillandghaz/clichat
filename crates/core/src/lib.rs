//! UI-independent logic for Clichat, shared by the app and the installer.
//!
//! - [`sessions`]: session history in `~/.claude/projects`
//! - [`errors`]: turning every failure into a clear explanation
//! - [`platform`]: everything that differs between Windows and Linux
//! - [`settings`]: the app's own preferences

pub mod errors;
pub mod platform;
pub mod sessions;
pub mod settings;
