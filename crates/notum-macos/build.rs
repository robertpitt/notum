fn main() {
    #[cfg(target_os = "macos")]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rerun-if-changed=src/preview.m");
        cc::Build::new()
            .file("src/preview.m")
            .flag("-fobjc-arc")
            .flag("-fblocks")
            .compile("notum_macos");
        for name in ["AppKit", "CoreGraphics", "WebKit"] {
            println!("cargo:rustc-link-lib=framework={name}");
        }
    }
}
