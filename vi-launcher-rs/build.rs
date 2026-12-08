fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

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
