fn main() {
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rerun-if-changed=icons/icon.ico");
    let mut res = winresource::WindowsResource::new();
    res.set_icon("icons/icon.ico");
    res.set_manifest_file("app.manifest");
    // SignPath checks these fields; keep them in step with installer/pixel-pal.nsi.
    res.set("ProductName", "Pixel Pal");
    res.set("FileDescription", "Pixel Pal");
    res.set("LegalCopyright", "Copyright (c) 2026 Vaban");
    if let Err(e) = res.compile() {
        println!("cargo:warning=winresource failed: {e}");
    }
}
