//! Embeds the app icon and version info into the Windows executable.
//! GPUI loads the window/taskbar icon from icon resource #1.

fn main() {
    println!("cargo:rerun-if-changed=assets/app.ico");
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon_with_id("assets/app.ico", "1")
            .set("ProductName", "Clichat")
            .set("FileDescription", "Clichat")
            .set("CompanyName", "Clichat contributors")
            .set("LegalCopyright", "PolyForm Strict License 1.0.0");
        if let Err(e) = res.compile() {
            println!("cargo:warning=icon resource not embedded: {e}");
        }
    }
}
