use std::{env, path::PathBuf, process::Command};

fn main() {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows")
        || env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc")
    {
        return;
    }

    println!("cargo:rerun-if-changed=assets/desktiles.rc");
    println!("cargo:rerun-if-changed=assets/desktiles.ico");

    let target = env::var("TARGET").expect("Cargo build target");
    let output = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo output directory"))
        .join("desktiles.res");
    let mut compiler =
        find_msvc_tools::find(&target, "rc.exe").unwrap_or_else(|| Command::new("rc.exe"));
    let status = compiler
        .current_dir("assets")
        .arg("/nologo")
        .arg("/fo")
        .arg(&output)
        .arg("desktiles.rc")
        .status()
        .expect("A Windows SDK with rc.exe is required to embed the DeskTiles icon");
    assert!(
        status.success(),
        "Failed to compile the DeskTiles icon resource: {status}"
    );

    println!("cargo:rustc-link-arg-bin=desktiles={}", output.display());
}
