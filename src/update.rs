//! New versions of CircuitForge. The only source is the latest published
//! release of our own GitHub repository: drafts and pre-releases do not count.
//! Nothing about the user or the project is sent.
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    path::PathBuf,
    process::{Command, Stdio},
    sync::Mutex,
};

const REPO: &str = "kirthivasan-mr/circuitforge";
const CURRENT: &str = env!("CARGO_PKG_VERSION");
/// The setup file that is being downloaded, to show how far it is.
static PART: Mutex<Option<PathBuf>> = Mutex::new(None);

struct Release {
    version: String,
    notes: String,
    /// Size and SHA-256 of the setup file, when the release has one.
    setup: Option<(u64, String)>,
}

fn numbers(version: &str) -> Option<[u32; 3]> {
    let parts: Vec<u32> = version
        .split('.')
        .map(|p| p.parse().ok())
        .collect::<Option<_>>()?;
    parts.try_into().ok()
}
fn setup_name(version: &str) -> String {
    format!("CircuitForge-Setup-{version}.exe")
}
/// Only HTTPS, also after a redirect.
fn curl() -> Command {
    let mut c = Command::new(if cfg!(windows) {
        r"C:\Windows\System32\curl.exe"
    } else {
        "curl"
    });
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x08000000);
    }
    c.env_remove("CIRCUITFORGE_AI_KEY")
        .args(["-q", "--fail", "--silent", "--globoff", "--location"])
        .args(["--proto", "=https", "--proto-redir", "=https"])
        .args(["--connect-timeout", "8", "--user-agent", "CircuitForge"])
        .stdin(Stdio::null())
        .stderr(Stdio::null());
    c
}
/// The latest release, when it is newer than this program.
fn newer() -> Result<Option<Release>> {
    if std::env::var("CIRCUITFORGE_UPDATES").is_ok_and(|v| v == "off") {
        return Ok(None);
    }
    let out = curl()
        .args(["--max-time", "20", "--max-filesize", "1048576"])
        .args(["--header", "Accept: application/vnd.github+json", "--url"])
        .arg(format!(
            "https://api.github.com/repos/{REPO}/releases/latest"
        ))
        .output()
        .context("curl is missing")?;
    ensure!(out.status.success(), "GitHub did not answer");
    let v: Value = serde_json::from_slice(&out.stdout).context("unexpected answer from GitHub")?;
    let tag = v["tag_name"].as_str().context("release without a tag")?;
    let found = numbers(tag.strip_prefix('v').unwrap_or(tag)).context("unknown release tag")?;
    if Some(found) <= numbers(CURRENT) {
        return Ok(None);
    }
    // Written again from the numbers, so that it is safe in names and links.
    let version = found.map(|n| n.to_string()).join(".");
    let setup = v["assets"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|a| a["name"] == setup_name(&version).as_str())
        .and_then(|a| {
            let sum = a["digest"].as_str()?.strip_prefix("sha256:")?;
            let valid = sum.len() == 64 && sum.bytes().all(|b| b.is_ascii_hexdigit());
            valid.then_some((a["size"].as_u64()?, sum.to_ascii_lowercase()))
        });
    Ok(Some(Release {
        version,
        notes: v["body"]
            .as_str()
            .unwrap_or("")
            .chars()
            .take(4000)
            .collect(),
        setup,
    }))
}
/// True for a copy that Setup installed. A portable copy is left alone.
fn installed() -> bool {
    cfg!(windows)
        && std::env::current_exe().is_ok_and(|e| e.with_file_name("unins000.exe").is_file())
}
fn folder() -> Result<PathBuf> {
    Ok(crate::active::directory()?.join("Updates"))
}

/// What the page needs for its button: empty without a newer release.
pub fn check() -> Result<Value> {
    let Some(r) = newer()? else {
        // Setup files of finished updates.
        if let Ok(dir) = folder() {
            let _ = std::fs::remove_dir_all(dir);
        }
        return Ok(json!({}));
    };
    Ok(json!({
        "version": r.version,
        "current": CURRENT,
        "notes": r.notes,
        "page": format!("https://github.com/{REPO}/releases/tag/v{}", r.version),
        "bytes": r.setup.as_ref().map(|s| s.0),
        "install": installed() && r.setup.is_some(),
    }))
}
/// Bytes of the setup file that have arrived.
pub fn progress() -> Value {
    let part = PART.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let bytes = part.and_then(|p| std::fs::metadata(p).ok());
    json!({"bytes": bytes.map_or(0, |m| m.len())})
}
/// Download the setup file, compare it with the checksum of the release and
/// open it. The release is looked up again: nothing is taken from the page.
pub fn install() -> Result<Value> {
    ensure!(installed(), "This copy was not installed with Setup");
    let r = newer()?.context("There is no newer release")?;
    let (size, sum) = r.setup.context("The release has no setup file")?;
    let dir = folder()?;
    std::fs::create_dir_all(&dir)?;
    let name = setup_name(&r.version);
    let part = dir.join(format!("{name}.part"));
    let _ = std::fs::remove_file(&part);
    *PART.lock().unwrap_or_else(|e| e.into_inner()) = Some(part.clone());
    // Slow lines may take long, but one that stands still is given up.
    let status = curl()
        .args(["--speed-limit", "500", "--speed-time", "30"])
        .args(["--max-filesize", &size.to_string(), "--output"])
        .arg(&part)
        .arg("--url")
        .arg(format!(
            "https://github.com/{REPO}/releases/download/v{}/{name}",
            r.version
        ))
        .stdout(Stdio::null())
        .status();
    let ready = status
        .context("curl is missing")
        .and_then(|s| {
            ensure!(
                s.success(),
                "The download failed. Check the connection and try again"
            );
            Ok(std::fs::read(&part)?)
        })
        .and_then(|data| {
            ensure!(
                format!("{:x}", Sha256::digest(&data)) == sum,
                "The downloaded file does not match the release, so it was not opened"
            );
            let file = dir.join(&name);
            std::fs::rename(&part, &file).context("The setup file is already open")?;
            Ok(file)
        });
    if ready.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    Command::new(ready?)
        .env_remove("CIRCUITFORGE_AI_KEY")
        .spawn()
        .context("Setup could not be opened")?;
    Ok(json!({"started": r.version}))
}
