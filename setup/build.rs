// Puts the MSI built by make-installers.bat inside Setup.exe, and gives the
// exe its icon plus a manifest saying it never needs admin rights (otherwise
// Windows would ask for admin just because the file name contains "Setup").
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-env-changed=FLASH_MSI");
    println!("cargo:rerun-if-changed=build.rs");
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("package.msi");
    match std::env::var("FLASH_MSI") {
        Ok(path) if std::path::Path::new(&path).is_file() => {
            println!("cargo:rerun-if-changed={path}");
            std::fs::copy(&path, &out).expect("copy MSI");
        }
        _ => {
            println!("cargo:warning=FLASH_MSI not set: building Setup.exe without an installer package. Use make-installers.bat.");
            std::fs::write(&out, b"").unwrap();
        }
    }

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../assets/icon.ico")
            .set("ProductName", "Flash Metadata Editor")
            .set("FileDescription", "Flash Metadata Editor Setup")
            .set("CompanyName", "Flash")
            .set("LegalCopyright", "Copyright (C) 2026 Anthony Pannett")
            .set("OriginalFilename", "FlashMetadataEditor-Setup.exe")
            .set_manifest(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security><requestedPrivileges><requestedExecutionLevel level="asInvoker" uiAccess="false"/></requestedPrivileges></security>
  </trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application><supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/></application>
  </compatibility>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
    </windowsSettings>
  </application>
</assembly>"#,
            );
        if let Err(e) = res.compile() {
            println!("cargo:warning=Could not embed the icon/manifest ({e}). Windows may ask for admin rights when Setup starts.");
        }
    }
}
