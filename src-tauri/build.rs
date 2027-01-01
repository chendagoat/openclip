use std::{env, fs, path::Path};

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
    pack_geometry_dash_mod();
    tauri_build::build()
}

/// openclip's part of Geometry Dash is built by itself, because that needs the game's own mod tools.
/// Without it, openclip says so when someone turns that game on.
fn pack_geometry_dash_mod() {
    // Watches the folder, because Cargo would build everything again each time if it watched a file
    // that isn't there.
    let folder = Path::new("../target/geometry-dash");
    let _ = fs::create_dir_all(folder);
    println!("cargo:rerun-if-changed={}", folder.display());
    let built = folder.join("openclip.geode");
    let to = Path::new(&env::var_os("OUT_DIR").unwrap()).join("openclip.geode");
    if built.is_file() {
        fs::copy(built, to).unwrap();
    } else {
        fs::write(to, []).unwrap();
    }
}
