// Embeds the app icon and version details into FlashMetadataEditor.exe.
fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico")
            .set("ProductName", "Flash Metadata Editor")
            .set("FileDescription", "Flash Metadata Editor")
            .set("CompanyName", "Flash")
            .set("LegalCopyright", "Copyright (C) 2026 Anthony Pannett")
            .set("OriginalFilename", "FlashMetadataEditor.exe");
        if let Err(e) = res.compile() {
            // Don't fail the build just because the Windows resource compiler is missing.
            println!("cargo:warning=Could not embed the app icon ({e}). The app still works, it just uses a default icon in Explorer.");
        }
    }
}
