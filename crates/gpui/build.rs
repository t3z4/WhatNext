//! Windows executable resources: the application icon
//! and the version metadata Explorer, the taskbar and
//! the uninstaller read. Without this the shipped
//! whatnext.exe carries no icon resource and no
//! ProductName, so Windows shows a blank placeholder
//! and names the file by its path alone.
//!
//! The script generates no Rust code and reads nothing
//! but the packaged icon. It is pinned by content hash
//! in the i18n lookup guard; any edit must be reviewed
//! against that claim before the pin moves. The
//! resource compiler dependency stands only under the
//! Windows target, so the body is cfg-gated the same
//! way and every other platform compiles a no-op.

#[cfg(windows)]
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let manifest_dir = std::env::var("CARGO_MANIFEST_DIR").expect("cargo sets the manifest dir");
    let icon = std::path::Path::new(&manifest_dir)
        .join("../../packaging/windows/whatnext.ico");
    println!("cargo:rerun-if-changed={}", icon.display());
    let mut resource = winresource::WindowsResource::new();
    resource.set_icon(&icon.to_string_lossy());
    resource.set("ProductName", "WhatNext");
    resource.set("FileDescription", "WhatNext");
    resource.set("CompanyName", "t3z4");
    resource.set("InternalName", "whatnext");
    resource.set("OriginalFilename", "whatnext.exe");
    resource.set("LegalCopyright", "t3z4");
    resource.compile().expect("windows resources compile");
}

#[cfg(not(windows))]
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
}
