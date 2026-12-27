//! Embeds the icon, manifest and version info into wisp.exe on Windows targets.

use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=assets/wisp.rc");
    println!("cargo:rerun-if-changed=assets/wisp.ico");
    println!("cargo:rerun-if-changed=assets/wisp.manifest");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if env == "msvc" {
        let res = out.join("wisp.res");
        let ok = Command::new(find_rc())
            .args(["/nologo", "/fo"])
            .arg(&res)
            .arg("assets/wisp.rc")
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if ok {
            println!("cargo:rustc-link-arg-bins={}", res.display());
        } else {
            println!("cargo:warning=rc.exe not found; wisp.exe will have no icon");
        }
    } else {
        let windres = std::env::var("WINDRES").unwrap_or_else(|_| "x86_64-w64-mingw32-windres".into());
        let obj = out.join("wisp-res.o");
        let ok = Command::new(&windres)
            .args(["--include-dir", "assets", "--input", "assets/wisp.rc", "--output-format=coff", "--output"])
            .arg(&obj)
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if ok {
            println!("cargo:rustc-link-arg-bins={}", obj.display());
        } else {
            println!("cargo:warning={windres} not found; wisp.exe will have no icon");
        }
    }
}

/// rc.exe is not on PATH outside a developer prompt; look in the Windows SDK.
fn find_rc() -> PathBuf {
    let base = PathBuf::from(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let mut found: Vec<PathBuf> = std::fs::read_dir(&base)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path().join("x64").join("rc.exe"))
        .filter(|p| p.is_file())
        .collect();
    found.sort();
    found.pop().unwrap_or_else(|| PathBuf::from("rc.exe"))
}
