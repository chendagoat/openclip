fn main() {
    // The Linux packages keep OBS's libraries in a folder of openclip's own. The older kind of
    // rpath also covers the libraries that OBS loads while running.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
        println!("cargo:rustc-link-arg-bins=-Wl,--disable-new-dtags");
        println!("cargo:rustc-link-arg-bins=-Wl,-rpath,$ORIGIN/../lib/x86_64-linux-gnu");
    }
    // The Mac app keeps them where Mac apps do.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rustc-link-arg-bins=-Wl,-rpath,@executable_path/../Frameworks");
        println!("cargo:rustc-link-arg-bins=-Wl,-rpath,@executable_path"); // while developing
    }
    tauri_build::build()
}
