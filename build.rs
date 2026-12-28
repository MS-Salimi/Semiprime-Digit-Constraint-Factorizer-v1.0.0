// =============================================================================
// File:            build.rs
// Purpose:         Zero-dependency Cargo build script that compiles the Windows
//                  resource script (assets/app.rc) and links the resulting icon
//                  and version metadata directly into the Windows .exe binary.
// Structure:       1. Target OS & environment detection (Windows MSVC vs GNU).
//                  2. Automatic rc.exe discovery (PATH and Windows 10/11 SDK
//                     installation directories) or windres.exe fallback for GNU.
//                  3. Resource compilation and Cargo linker argument emission.
// Required Inputs: assets/app.rc, assets/app_icon.ico, and Windows SDK rc.exe
//                  (or MinGW windres.exe) during Windows target builds.
// Final Output:    Compiled resource file inside OUT_DIR linked into the final
//                  executable binary (skipped cleanly on non-Windows targets).
// =============================================================================

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Searches PATH and standard Windows Kits directories for Microsoft's `rc.exe`.
fn find_rc_exe() -> Option<PathBuf> {
    // 1. Check if `rc.exe` is already accessible via PATH (e.g., MSVC Dev Cmd).
    if Command::new("rc.exe")
        .arg("/?")
        .output()
        .is_ok()
    {
        return Some(PathBuf::from("rc.exe"));
    }

    // 2. Scan standard Windows Kits 10 SDK bin folders, preferring the newest version.
    let kits_bases = [
        r"C:\Program Files (x86)\Windows Kits\10\bin",
        r"C:\Program Files\Windows Kits\10\bin",
    ];
    let arch_dir = match env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("x86") => "x86",
        Ok("aarch64") => "arm64",
        _ => "x64",
    };

    let mut candidates: Vec<PathBuf> = Vec::new();
    for base in &kits_bases {
        let base_path = Path::new(base);
        if let Ok(entries) = fs::read_dir(base_path) {
            for entry in entries.flatten() {
                let path = entry.path().join(arch_dir).join("rc.exe");
                if path.is_file() {
                    candidates.push(path);
                }
            }
        }
        // Fallback path directly under bin/<arch>/rc.exe
        let direct = base_path.join(arch_dir).join("rc.exe");
        if direct.is_file() {
            candidates.push(direct);
        }
    }

    candidates.sort();
    candidates.pop()
}

/// Locates GNU `windres` for MinGW targets.
fn find_windres() -> Option<PathBuf> {
    for candidate in &["windres.exe", "windres", "x86_64-w64-mingw32-windres"] {
        if Command::new(candidate).arg("--version").output().is_ok() {
            return Some(PathBuf::from(candidate));
        }
    }
    None
}

fn main() {
    // Re-run this build script whenever the resource script or icon changes.
    println!("cargo:rerun-if-changed=assets/app.rc");
    println!("cargo:rerun-if-changed=assets/app_icon.ico");

    // Only compile Windows PE resources when targeting Windows.
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR not set"));
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR not set"));
    let rc_file = manifest_dir.join("assets").join("app.rc");
    let assets_dir = manifest_dir.join("assets");

    assert!(
        rc_file.is_file(),
        "Missing Windows resource script at {}",
        rc_file.display()
    );

    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();

    if target_env == "msvc" {
        let rc_exe = find_rc_exe().expect(
            "Unable to locate Windows SDK rc.exe. Ensure Visual Studio Build Tools \
             (or ilammy/msvc-dev-cmd on GitHub Actions) is active.",
        );
        let res_out = out_dir.join("app.res");

        let status = Command::new(&rc_exe)
            .arg("/nologo")
            .arg("/i")
            .arg(&assets_dir)
            .arg("/fo")
            .arg(&res_out)
            .arg(&rc_file)
            .status()
            .expect("Failed to execute rc.exe");

        assert!(
            status.success(),
            "rc.exe failed to compile {} with status {}",
            rc_file.display(),
            status
        );

        // Pass the compiled .res file directly to the MSVC binary linker.
        println!("cargo:rustc-link-arg-bins={}", res_out.display());
    } else if target_env == "gnu" {
        let windres = find_windres().expect("Unable to locate GNU windres tool.");
        let obj_out = out_dir.join("app_res.o");

        let status = Command::new(&windres)
            .arg("-I")
            .arg(&assets_dir)
            .arg("-i")
            .arg(&rc_file)
            .arg("-o")
            .arg(&obj_out)
            .status()
            .expect("Failed to execute windres");

        assert!(
            status.success(),
            "windres failed to compile {} with status {}",
            rc_file.display(),
            status
        );

        println!("cargo:rustc-link-arg-bins={}", obj_out.display());
    }
}
