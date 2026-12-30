use std::{env, process::Command};

fn main() {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }
    for input in ["Package.swift", "Package.resolved", "Sources"] {
        println!("cargo:rerun-if-changed={input}");
    }
    let profile = env::var("PROFILE").unwrap();
    let mut swift = Command::new("swift");
    swift.args([
        "build",
        "--disable-automatic-resolution",
        "--configuration",
        &profile,
    ]);
    let path = swift.arg("--show-bin-path").output().unwrap();
    assert!(path.status.success(), "SwiftPM product path unavailable");
    let bin = String::from_utf8(path.stdout).unwrap();
    let bin = bin.trim();
    assert!(
        Command::new("swift")
            .args([
                "build",
                "--disable-automatic-resolution",
                "--configuration",
                &profile,
                "--product",
                "CallMedia"
            ])
            .status()
            .unwrap()
            .success()
    );
    println!("cargo:rustc-link-search=native={bin}");
    println!("cargo:bin={bin}");
    if profile == "debug" {
        println!("cargo:rustc-link-arg=-Wl,-rpath,{bin}");
    }
}
