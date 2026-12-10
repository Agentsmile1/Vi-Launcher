fn main() {
    // The icon and version resource go into a Windows program, and the crate that writes them only
    // exists on a Windows build machine, so a Linux build skips them.
    #[cfg(windows)]
    {
        if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
            windows_resource();
        }
    }
}

#[cfg(windows)]
fn windows_resource() {
    println!("cargo:rerun-if-changed=assets/app.ico");

    let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_default();

    let mut resource = winresource::WindowsResource::new();
    resource.set_icon("assets/app.ico");
    resource.set("FileDescription", "Vi Launcher");
    resource.set("ProductName", "Vi Launcher");
    resource.set("OriginalFilename", "ViLauncher.exe");
    resource.set("FileVersion", &version);
    resource.set("ProductVersion", &version);

    if let Err(err) = resource.compile() {
        panic!("embedding the Windows icon and version info failed: {err}");
    }
}
