use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=../../packaging/windows/ferret.rc");
    println!("cargo:rerun-if-changed=../../packaging/windows/ferret.ico");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let Ok(out_dir) = env::var("OUT_DIR").map(PathBuf::from) else {
        return;
    };
    let manifest_dir = env::var("CARGO_MANIFEST_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."));
    let rc_path = manifest_dir.join("../../packaging/windows/ferret.rc");
    if !rc_path.is_file() {
        return;
    }

    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    let res_file = out_dir.join("ferret.res");

    let compiled = if target_env == "msvc" {
        Command::new("rc.exe")
            .arg("/nologo")
            .arg("/fo")
            .arg(&res_file)
            .arg(&rc_path)
            .status()
            .is_ok_and(|s| s.success())
    } else {
        ["x86_64-w64-mingw32-windres", "windres"].iter().any(|tool| {
            Command::new(tool)
                .arg(&rc_path)
                .arg("-O")
                .arg("coff")
                .arg("-o")
                .arg(&res_file)
                .status()
                .is_ok_and(|s| s.success())
        })
    };

    if compiled && res_file.is_file() {
        println!("cargo:rustc-link-arg-bin=ferret-rs={}", res_file.display());
    }
}
