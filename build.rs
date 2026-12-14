fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rerun-if-changed=src/macos/native.m");
        if cfg!(target_os = "macos") {
            cc::Build::new().file("src/macos/native.m").flag("-fobjc-arc").compile("pixel_native");
            for framework in ["AppKit", "CoreGraphics", "CoreAudio", "AudioToolbox", "IOKit", "Carbon", "QuartzCore", "CoreText", "ScreenCaptureKit", "CoreMedia", "CoreVideo", "ApplicationServices", "ImageIO", "CoreServices"] {
                println!("cargo:rustc-link-lib=framework={framework}");
            }
        }
        return;
    }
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
