use std::path::Path;
use std::process::Command;

fn main() {
    speech();
    tauri_build::build();
}

/// Compiles the helper that turns speech into text. Its API needs the macOS 26 SDK,
/// which comes with Xcode; the command line tools alone are often older.
fn speech() {
    println!("cargo:rerun-if-changed=speech/main.swift");
    println!("cargo:rerun-if-env-changed=DEVELOPER_DIR");
    std::fs::create_dir_all("binaries/speech").expect("binaries/speech");
    let mut swift = Command::new("xcrun");
    let xcode = "/Applications/Xcode.app/Contents/Developer";
    if std::env::var_os("DEVELOPER_DIR").is_none() && Path::new(xcode).exists() {
        swift.env("DEVELOPER_DIR", xcode);
    }
    let ok = swift
        .args(["--sdk", "macosx", "swiftc", "-O", "-swift-version", "5"])
        .args(["-target", "arm64-apple-macos26.0", "speech/main.swift"])
        .args(["-o", "binaries/speech/noctado-speech"])
        .status()
        .is_ok_and(|s| s.success());
    assert!(ok, "speech/main.swift braucht Xcode 26 oder neuer");
}
