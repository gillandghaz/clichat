// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 gillandghaz and Clichat contributors

//! Embeds the setup icon and version info into the Windows executable, and
//! what setup installs (scripts/package.ps1 sets both):
//! - CLICHAT_PAYLOAD: the release build of Clichat. Without it, setup builds
//!   but reports that it has nothing to install.
//! - CLICHAT_UNINSTALLER: this same program built without a payload, so the
//!   installed uninstaller is small. Without it, setup copies itself.

use sha2::{Digest, Sha256};
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=../app/assets/app.ico");

    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("payload.rs");
    let code = embed("APP", "CLICHAT_PAYLOAD") + &embed("UNINSTALLER", "CLICHAT_UNINSTALLER");
    std::fs::write(out, code).unwrap();

    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon_with_id("../app/assets/app.ico", "1")
            .set("ProductName", "Clichat")
            .set("FileDescription", "Clichat Setup")
            .set("CompanyName", "Clichat contributors")
            .set("LegalCopyright", "Copyright (C) 2026 gillandghaz and Clichat contributors. GPL-3.0-or-later.");
        if let Err(e) = res.compile() {
            println!("cargo:warning=icon resource not embedded: {e}");
        }
    }
}

/// `pub const NAME: Option<&[u8]>` (deflate-compressed), `NAME_SIZE` (bytes
/// once unpacked) and `NAME_SHA256` (of the unpacked bytes, so setup can
/// prove what it writes), filled from the file the env var names.
fn embed(name: &str, var: &str) -> String {
    println!("cargo:rerun-if-env-changed={var}");
    let Some(p) = std::env::var(var).ok().map(PathBuf::from).and_then(|p| p.canonicalize().ok()) else {
        return format!(
            "#[allow(dead_code)]\npub const {name}: Option<&[u8]> = None;\n#[allow(dead_code)]\npub const {name}_SIZE: u64 = 0;\n#[allow(dead_code)]\npub const {name}_SHA256: &str = \"\";\n"
        );
    };
    println!("cargo:rerun-if-changed={}", p.display());
    let raw = std::fs::read(&p).unwrap_or_else(|e| panic!("{var}: can't read {}: {e}", p.display()));
    let packed = miniz_oxide::deflate::compress_to_vec(&raw, 9);
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join(format!("{name}.deflate"));
    std::fs::write(&out, &packed).unwrap();
    let hash: String = Sha256::digest(&raw).iter().map(|b| format!("{b:02x}")).collect();
    format!(
        "pub const {name}: Option<&[u8]> = Some(include_bytes!({:?}));\npub const {name}_SIZE: u64 = {};\npub const {name}_SHA256: &str = {hash:?};\n",
        out.display().to_string(),
        raw.len()
    )
}
