//! UI-independent logic for Clichat, shared by the app and the installer.
//!
//! - [`errors`]: turning every failure into a clear explanation
//! - [`platform`]: everything that differs between Windows and Linux

pub mod errors;
pub mod platform;
