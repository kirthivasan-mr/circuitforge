// Embed assets/icon.ico and the product name and version into the executable on
// Windows (GNU toolchain via windres). Without windres the build only warns, unless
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
    let rc = out.with_extension("rc");
    std::fs::write(
        &rc,
        std::fs::read_to_string("assets/icon.rc").unwrap() + &details(),
    )
    .unwrap();
    let ok = Command::new(&windres)
        .current_dir("assets")
        .args(["--include-dir", ".", "-O", "coff", "-i"])
        .arg(&rc)
        .arg("-o")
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
/// What Windows shows under Properties, Details. Code signing needs it too.
fn details() -> String {
    let version = env::var("CARGO_PKG_VERSION").unwrap();
    let numbers = version.replace('.', ",") + ",0";
    let text: String = [
        ("CompanyName", "CircuitForge contributors"),
        ("FileDescription", "CircuitForge"),
        ("FileVersion", &version),
        ("InternalName", "circuitforge"),
        (
            "LegalCopyright",
            "CircuitForge contributors, GPL-3.0-or-later",
        ),
        ("OriginalFilename", "CircuitForge.exe"),
        ("ProductName", "CircuitForge"),
        ("ProductVersion", &version),
    ]
    .iter()
    .map(|(name, value)| format!("VALUE \"{name}\", \"{value}\"\n"))
    .collect();
    format!(
        "\n1 VERSIONINFO\nFILEVERSION {numbers}\nPRODUCTVERSION {numbers}\nFILEOS 0x40004\nFILETYPE 1\nBEGIN\n\
         BLOCK \"StringFileInfo\"\nBEGIN\nBLOCK \"040904B0\"\nBEGIN\n{text}END\nEND\n\
         BLOCK \"VarFileInfo\"\nBEGIN\nVALUE \"Translation\", 0x409, 0x4B0\nEND\nEND\n"
    )
}
