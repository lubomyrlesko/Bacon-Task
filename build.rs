use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    for name in ["BaconTask.ico", "BaconTask.rc", "BaconTask.manifest"] {
        println!("cargo:rerun-if-changed=assets/{name}");
    }
    assert_eq!(
        env::var("TARGET").unwrap(),
        "x86_64-pc-windows-msvc",
        "Use stable Rust for Windows x64 MSVC"
    );
    let kits =
        PathBuf::from(env::var_os("ProgramFiles(x86)").unwrap()).join(r"Windows Kits\10\bin");
    let rc = fs::read_dir(kits)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path().join(r"x64\rc.exe"))
        .filter(|file| file.is_file())
        .max()
        .unwrap_or_else(|| "rc.exe".into());
    let output = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("BaconTask.res");
    let status = Command::new(rc)
        .current_dir("assets")
        .args(["/nologo", "/fo"])
        .arg(&output)
        .arg("BaconTask.rc")
        .status()
        .expect("Install the Windows SDK with Visual Studio C++ Build Tools");
    assert!(status.success(), "Resource compilation failed");
    println!("cargo:rustc-link-arg-bin=BaconTask={}", output.display());
    println!("cargo:rustc-link-arg-bin=BaconTask=/MANIFEST:NO");
}
