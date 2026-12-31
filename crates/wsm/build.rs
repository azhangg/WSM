//! Embeds the application icon into the PE resources of `wsm.exe`.
//!
//! Explorer reads the icon group from the executable itself; the running window
//! additionally sets the same artwork through `WindowAttributes::with_window_icon`.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn find_rc() -> Option<PathBuf> {
    if let Ok(p) = env::var("WSM_RC") {
        let p = PathBuf::from(p);
        if p.is_file() {
            return Some(p);
        }
    }
    // The MSVC linker may come from a self-contained SDK whose bin directory is
    // not on PATH; derive rc.exe from the INCLUDE/LIB directories Cargo already
    // receives for this target.
    for key in ["INCLUDE", "LIB"] {
        if let Ok(v) = env::var(key) {
            for dir in v.split(';').filter(|s| !s.is_empty()) {
                let p = Path::new(dir);
                let mut bases: Vec<&Path> = Vec::new();
                bases.push(p);
                if let Some(parent) = p.parent() {
                    bases.push(parent);
                }
                for base in bases {
                    for suffix in ["bin", "bin/x64", "bin/x86", "bin/amd64"] {
                        let exe = base.join(suffix).join("rc.exe");
                        if exe.is_file() {
                            return Some(exe);
                        }
                    }
                }
            }
        }
    }
    if Command::new("rc.exe").arg("/?").output().is_ok() {
        return Some(PathBuf::from("rc.exe"));
    }
    None
}

fn main() {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let ico = manifest.join("../../assets/icon/wsm.ico");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={}", ico.display());
    println!("cargo:rerun-if-env-changed=WSM_RC");

    let rc_file = out.join("wsm_icon.rc");
    let res_file = out.join("wsm_icon.res");
    let ico = ico.canonicalize().unwrap_or(ico);
    // The resource compiler treats backslashes inside string literals as escapes.
    let ico_escaped = ico.display().to_string().replace('\\', "\\\\");
    let rc_text = format!("1 ICON \"{ico_escaped}\"\n");
    fs::write(&rc_file, rc_text).expect("write wsm_icon.rc");

    let rc = find_rc().expect(
        "找不到 rc.exe：请安装 Windows SDK，设置 WSM_RC 环境变量，或将其 bin 目录加入 PATH",
    );
    let status = Command::new(&rc)
        .arg("/nologo")
        .arg("/fo")
        .arg(&res_file)
        .arg(&rc_file)
        .status()
        .unwrap_or_else(|e| panic!("无法启动 {}: {e}", rc.display()));
    if !status.success() {
        panic!("{} 编译图标资源失败 (exit {:?})", rc.display(), status.code());
    }
    println!("cargo:rustc-link-arg-bin=wsm={}", res_file.display());
}
