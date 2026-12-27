fn main() {
    slint_build::compile("ui/appwindow.slint").expect("Slint compile failed");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=ui/assets/app_icon.ico");
        let mut res = winresource::WindowsResource::new();
        res.set_icon("ui/assets/app_icon.ico");
        res.set("ProductName", "GitHub Store");
        res.set("FileDescription", "GitHub Store - Pure Rust Edition");
        res.set("CompanyName", "tanle-mtr");
        res.set(
            "LegalCopyright",
            "Copyright (c) 2026 tanle-mtr (Apache-2.0)",
        );
        res.set("OriginalFilename", "github-store.exe");
        res.set("ProductVersion", env!("CARGO_PKG_VERSION"));
        res.set("FileVersion", env!("CARGO_PKG_VERSION"));
        if let Err(e) = res.compile() {
            println!("cargo:warning=Windows icon resource compile failed: {e}");
        }
    }
}
