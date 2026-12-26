// Embed assets/icon.ico as the executable's icon on Windows (GNU toolchain
// via windres). Without windres the build only warns, unless
// CIRCUITFORGE_REQUIRE_ICON=1 is set. tests/package.py checks release files.
use std::{env, path::PathBuf, process::Command};
fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=assets/icon.rc");
    println!("cargo:rerun-if-env-changed=CIRCUITFORGE_REQUIRE_ICON");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out = PathBuf::from(env::var("OUT_DIR").unwrap()).join("icon.res.o");
    let windres = env::var("WINDRES").unwrap_or_else(|_| "windres".into());
    let ok = Command::new(&windres)
        .current_dir("assets")
        .args(["icon.rc", "-O", "coff", "-o"])
        .arg(&out)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if ok {
        println!("cargo:rustc-link-arg-bins={}", out.display());
    } else {
        assert!(
            env::var("CIRCUITFORGE_REQUIRE_ICON").as_deref() != Ok("1"),
            "windres not found, and a release needs the icon. Install MinGW binutils or set WINDRES"
        );
        println!("cargo:warning=windres not found; executable built without an icon");
    }
}
