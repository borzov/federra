use std::{env, process::Command};

fn main() {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }
    for input in [
        "Package.swift",
        "Package.resolved",
        "Sources",
        "Tests/Signals",
    ] {
        println!("cargo:rerun-if-changed={input}");
    }
    let profile = env::var("PROFILE").unwrap();
    let swift = || {
        let mut command = Command::new("swift");
        command.args([
            "build",
            "--disable-automatic-resolution",
            "--configuration",
            &profile,
        ]);
        if profile == "debug" {
            command.args(["--traits", "CallLab"]);
        }
        command
    };
    let path = swift().arg("--show-bin-path").output().unwrap();
    assert!(path.status.success(), "SwiftPM product path unavailable");
    let bin = String::from_utf8(path.stdout).unwrap();
    let bin = bin.trim();
    assert!(
        swift()
            .args(["--product", "CallMedia"])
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
