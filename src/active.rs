use crate::project::Project;
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::OnceLock,
};

pub const MISSING: &str = "No project is open in CircuitForge. Do not design in your own workspace folder instead, and do not write KiCad files yourself. For a new design call cf_open with new {\"name\":\"...\"}: it makes the project and opens it in CircuitForge. To work on an existing one, ask the user to open it in CircuitForge";
/// A new project an agent asked for, until a window that is open without a
/// project takes it.
const REQUEST: &str = "open-request.json";
const REQUEST_MS: u128 = 30_000;
const VIEW: &str = "last-view.json";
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
/// The project that was open last and the sheet that was shown, for the next start.
/// None while another window has it open, so that one project is not edited twice.
pub fn last() -> Option<(PathBuf, Value)> {
    let dir = directory().ok()?;
    let read = |name: &str| -> Option<Value> {
        serde_json::from_slice(&fs::read(dir.join(name)).ok()?).ok()
    };
    let path = read("active-project.json")?["path"].as_str()?.to_owned();
    if current().is_ok() {
        return None;
    }
    let view = read(VIEW).filter(|v| v["path"] == path.as_str());
    Some((
        path.into(),
        view.map_or(Value::Null, |v| v["sheet"].clone()),
    ))
}
/// True while another CircuitForge window has a project open.
pub fn others() -> bool {
    let own = SESSION.get().map(|s| s.0.as_str());
    let Ok(files) = directory().and_then(|d| Ok(fs::read_dir(d)?)) else {
        return false;
    };
    files.flatten().any(|f| {
        let name = f.file_name();
        let name = name.to_string_lossy();
        name.starts_with("session-")
            && Some(&*name) != own
            && fs::File::open(f.path())
                .is_ok_and(|f| matches!(f.try_lock_shared(), Err(fs::TryLockError::WouldBlock)))
    })
}
/// Remember which sheet is shown, or null for the board.
pub fn save_view(p: &Project, sheet: &Value) -> Result<()> {
    let dir = directory()?;
    fs::create_dir_all(&dir)?;
    let data = json!({"path":plain(&p.path()),"sheet":sheet.as_str()});
    atomic(&dir.join(VIEW), &serde_json::to_vec(&data)?)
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
fn now_ms() -> Result<u128> {
    Ok(std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_millis())
}
pub fn plain(path: &Path) -> String {
    let path = path.to_string_lossy();
    path.strip_prefix(r"\\?\").unwrap_or(&path).to_owned()
}
/// The project an agent asked to open. Each request is handed out once.
pub fn take_request() -> Option<String> {
    let file = directory().ok()?.join(REQUEST);
    let v: Value = serde_json::from_slice(&fs::read(&file).ok()?).ok()?;
    fs::remove_file(&file).ok()?;
    let asked = u128::from(v["t"].as_u64()?);
    (now_ms().ok()?.saturating_sub(asked) < REQUEST_MS)
        .then(|| v["path"].as_str().map(str::to_owned))?
}
/// Show a project in CircuitForge: in a window that has none open yet, otherwise
/// in a new window. Returns once the project is the active one.
pub fn show(p: &Project) -> Result<Project> {
    use std::time::{Duration, Instant};
    let path = plain(&p.path());
    let dir = directory()?;
    fs::create_dir_all(&dir)?;
    let file = dir.join(REQUEST);
    atomic(
        &file,
        &serde_json::to_vec(&json!({"path":path,"t":now_ms()? as u64}))?,
    )?;
    let begin = Instant::now();
    let mut started = false;
    while begin.elapsed() < Duration::from_secs(30) {
        if let Ok(open) = current()
            && open.path() == p.path()
        {
            return Ok(open);
        }
        if !started && begin.elapsed() > Duration::from_secs(3) {
            started = true;
            // Nobody took the request, so no window is waiting for a project.
            if fs::remove_file(&file).is_ok() {
                std::process::Command::new(std::env::current_exe()?)
                    .arg(&path)
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .spawn()?;
            }
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    anyhow::bail!(
        "The project {path} was created, but CircuitForge did not open it. Ask the user to open it there, then call cf_open again"
    )
}
pub fn mcp_config() -> Result<Value> {
    Ok(json!({"command":std::env::current_exe()?,"args":["mcp"]}))
}
