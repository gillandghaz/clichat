//! Embeds the setup icon and version info into the Windows executable.

fn main() {
    println!("cargo:rerun-if-changed=../app/assets/app.ico");
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon_with_id("../app/assets/app.ico", "1")
            .set("ProductName", "Clichat")
            .set("FileDescription", "Clichat Setup")
            .set("CompanyName", "Clichat contributors")
            .set("LegalCopyright", "PolyForm Strict License 1.0.0");
        if let Err(e) = res.compile() {
            println!("cargo:warning=icon resource not embedded: {e}");
        }
    }
}
