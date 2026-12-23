use crate::project::Project;
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::OnceLock,
};

pub const MISSING: &str = "Open or create a project in CircuitForge first";
pub fn home() -> Result<PathBuf> {
    Ok(std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .context("home folder")?
        .into())
}
pub fn documents() -> Result<PathBuf> {
    Ok(home()?.join("Documents/CircuitForge"))
}
pub fn directory() -> Result<PathBuf> {
    Ok(std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or(home()?.join(".local/share"))
        .join("CircuitForge"))
}
pub fn atomic(path: &Path, data: &[u8]) -> Result<()> {
    let mut t = tempfile::NamedTempFile::new_in(path.parent().context("parent")?)?;
    t.write_all(data)?;
    t.as_file().sync_all()?;
    t.persist(path)?;
    Ok(())
}
// The OS releases the session lock even on a native window exit or crash.
static SESSION: OnceLock<(String, fs::File)> = OnceLock::new();
pub fn publish(p: &Project, revision: &Value) -> Result<()> {
    let dir = directory()?;
    fs::create_dir_all(&dir)?;
    if SESSION.get().is_none() {
        let file = tempfile::Builder::new()
            .prefix("session-")
            .tempfile_in(&dir)?;
        let name = file
            .path()
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        let (file, _) = file.keep()?;
        file.try_lock()?;
        let _ = SESSION.set((name, file));
    }
    let path = p.path();
    let path = path.to_string_lossy();
    let data = json!({"path":path.strip_prefix(r"\\?\").unwrap_or(&path),"revision":revision,"session":SESSION.get().unwrap().0,"updated_at":std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_millis()});
    atomic(
        &dir.join("active-project.json"),
        &serde_json::to_vec(&data)?,
    )
}
pub fn current() -> Result<Project> {
    let dir = directory()?;
    let v: Value = serde_json::from_slice(&fs::read(dir.join("active-project.json"))?)?;
    let name = v["session"].as_str().context(MISSING)?;
    ensure!(
        name.starts_with("session-") && !name.contains(['/', '\\', ':']),
        MISSING
    );
    let lock = fs::File::open(dir.join(name))?;
    ensure!(
        matches!(
            lock.try_lock_shared(),
            Err(std::fs::TryLockError::WouldBlock)
        ),
        MISSING
    );
    Project::new(v["path"].as_str().context(MISSING)?)?.live()
}
pub fn mcp_config() -> Result<Value> {
    Ok(json!({"command":std::env::current_exe()?,"args":["mcp"]}))
}
