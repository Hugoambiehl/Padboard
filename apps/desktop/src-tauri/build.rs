fn main() {
    // Media Foundation (the second screen on Windows) is missing from
    // Windows N without the Media Feature Pack: its DLL is loaded on first
    // use, after `screen::windows` checked it is there, so Padboard still
    // starts (and says what to install). Checked by a test reading the
    // test binary's import table.
    let target = |key: &str| std::env::var(key).unwrap_or_default();
    if target("CARGO_CFG_TARGET_OS") == "windows" && target("CARGO_CFG_TARGET_ENV") == "msvc" {
        println!("cargo:rustc-link-arg=/DELAYLOAD:mfplat.dll");
        println!("cargo:rustc-link-arg=delayimp.lib");
    }
    tauri_build::build()
}
