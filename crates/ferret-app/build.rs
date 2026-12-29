//! Puts the icon and the version inside of the program of Windows.
use std::env;

fn main() {
    println!("cargo:rerun-if-changed=../../packaging/windows/ferret.rc");
    println!("cargo:rerun-if-changed=../../packaging/windows/ferret.ico");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let version = env::var("CARGO_PKG_VERSION").unwrap_or_default();
    let numbers = version.split(['-', '+']).next().unwrap_or_default().replace('.', ",");
    let macros = [
        format!("FERRET_NUMBERS={numbers},0"),
        format!("FERRET_VERSION=\"{version}\""),
    ];
    let done = embed_resource::compile_for("../../packaging/windows/ferret.rc", ["ferret-rs"], &macros);
    // On Windows a program without its icon is not finished, and it was published like that
    // because nothing was said. From another system the tools may not be there.
    let result = done.manifest_required();
    if cfg!(windows) {
        if let Err(e) = result {
            println!("cargo::error=the icon of the program cannot be put in: {e}");
        }
    } else if let Err(e) = result {
        println!("cargo:warning=the program will not have its icon: {e}");
    }
}
