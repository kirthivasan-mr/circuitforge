use anyhow::{Context, Result, ensure};
use circuitforge_core::{board, policy};
pub(crate) mod archive;
mod autoroute;
mod catalog;
mod feed;
pub use feed::summarize;
mod live;
mod manufacturing;
mod model3d;
mod quality;
mod review;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Move {
    pub revision: String,
    pub id: String,
    pub x_nm: i64,
    pub y_nm: i64,
    #[serde(default)]
    pub turns: u8,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Draft {
    #[serde(default)]
    pub board: Option<board::BoardSize>,
    #[serde(default)]
    pub fab_profile: Option<quality::Profile>,
    #[serde(default)]
    pub autoroute: Option<autoroute::Options>,
    #[serde(default)]
    pub sync_pcb: bool,
    #[serde(default)]
    pub layout: Option<String>,
    #[serde(default)]
    pub placements: Vec<board::Placement>,
    pub revision: String,
    pub moves: Vec<Move>,
    pub routes: Vec<board::Route>,
    #[serde(default)]
    pub copper: board::CopperEdit,
    pub sheets: Vec<board::schematic::SheetEdit>,
    #[serde(default)]
    pub zones: Vec<board::Zone>,
}
fn uuid() -> Result<String> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|_| anyhow::anyhow!("randomness unavailable"))?;
    bytes[6] = (bytes[6] & 15) | 64;
    bytes[8] = (bytes[8] & 63) | 128;
    let s = bytes.iter().map(|x| format!("{x:02x}")).collect::<String>();
    Ok(format!(
        "{}-{}-{}-{}-{}",
        &s[..8],
        &s[8..12],
        &s[12..16],
        &s[16..20],
        &s[20..]
    ))
}

fn hash(s: impl AsRef<[u8]>) -> String {
    format!("{:x}", Sha256::digest(s))
}
/// Local editor state, locks and history. Never part of a revision or a commit.
fn ignored(name: &str) -> bool {
    name.ends_with(".kicad_prl")
        || name.ends_with(".lck")
        || name == ".git"
        || name == ".circuitforge"
        || name.ends_with("-backups")
}
fn tree(p: &Path, to: Option<&Path>) -> Result<String> {
    let mut entries = fs::read_dir(p)?.collect::<std::io::Result<Vec<_>>>()?;
    entries.sort_by_key(|e| e.file_name());
    let mut manifest = vec![];
    for e in entries {
        let path = e.path();
        let name = e
            .file_name()
            .into_string()
            .map_err(|_| anyhow::anyhow!("invalid filename"))?;
        let kind = e.file_type()?;
        ensure!(kind.is_file() || kind.is_dir(), "links unsupported");
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            ensure!(
                e.metadata()?.file_attributes() & 1024 == 0,
                "reparse point unsupported"
            );
        }
        if ignored(&name) {
            continue;
        }
        let dest = to.map(|t| t.join(&name));
        let digest = if kind.is_dir() {
            if let Some(d) = &dest {
                fs::create_dir(d)?;
            }
            tree(&path, dest.as_deref())?
        } else {
            let bytes = fs::read(&path)?;
            if let Some(d) = dest {
                fs::File::create_new(d)?.write_all(&bytes)?;
            }
            hash(bytes)
        };
        manifest.push((name, kind.is_dir(), digest));
    }
    Ok(hash(serde_json::to_vec(&manifest)?))
}
pub(crate) fn cli() -> PathBuf {
    if let Some(c) = std::env::var_os("CIRCUITFORGE_KICAD") {
        return c.into();
    }
    if cfg!(windows) {
        for var in ["LOCALAPPDATA", "ProgramFiles"] {
            if let Some(dir) = std::env::var_os(var) {
                let p = PathBuf::from(dir)
                    .join(if var == "LOCALAPPDATA" {
                        "Programs/KiCad"
                    } else {
                        "KiCad"
                    })
                    .join("10.0/bin/kicad-cli.exe");
                if p.is_file() {
                    return p;
                }
            }
        }
    }
    "kicad-cli".into()
}
fn footprint(id: &str) -> Result<String> {
    let (group, name) = id.split_once(':').context("invalid package ID")?;
    ensure!(
        [group, name].iter().all(|s| !s.is_empty()
            && !s.contains(['/', '\\', ':', '"'])
            && !s.chars().any(char::is_control)
            && !matches!(*s, "." | "..")),
        "invalid package ID"
    );
    let relative = format!("{group}.pretty/{name}.kicad_mod");
    let exe = cli();
    let mut roots = Vec::new();
    if let Some(path) = std::env::var_os("KICAD10_FOOTPRINT_DIR") {
        roots.push(PathBuf::from(path));
    } else {
        if let Some(prefix) = exe.parent().and_then(Path::parent) {
            roots.push(prefix.join("share/kicad/footprints"));
        }
        #[cfg(target_os = "linux")]
        roots.extend([
            PathBuf::from("/usr/share/kicad/footprints"),
            PathBuf::from("/usr/local/share/kicad/footprints"),
        ]);
    }
    let path = roots
        .iter()
        .map(|r| r.join(&relative))
        .find(|p| p.is_file())
        .with_context(|| {
            format!("Missing {id}. Install KiCad 10 footprints or set KICAD10_FOOTPRINT_DIR")
        })?;
    fs::read_to_string(path).context("cannot read KiCad footprint")
}
fn kicad(input: &Path, out: &Path, args: &[&str]) -> Result<()> {
    run_kicad(input, Some(out), args, None)
}
fn run_kicad(input: &Path, out: Option<&Path>, args: &[&str], log: Option<&Path>) -> Result<()> {
    let mut command = Command::new(cli());
    command.env_remove("CIRCUITFORGE_AI_KEY");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    command.args(args);
    if let Some(out) = out {
        command
            .arg("-o")
            .arg(out.file_name().context("report name")?);
    }
    let (stdout, stderr) = match log {
        Some(path) => {
            let file = fs::File::create(path)?;
            (file.try_clone()?.into(), file.into())
        }
        None => (Stdio::null(), Stdio::inherit()),
    };
    let mut child = command
        // KiCad may create a local KiCad/10.0 preferences tree when a
        // profile is unavailable. Run from the scratch parent, outside both
        // digest-protected project copies.
        .current_dir(
            input
                .parent()
                .and_then(Path::parent)
                .context("scratch folder")?,
        )
        .arg(
            Path::new(
                input
                    .parent()
                    .and_then(Path::file_name)
                    .context("board folder")?,
            )
            .join(input.file_name().context("board name")?),
        )
        .stdin(Stdio::null())
        .stdout(stdout)
        .stderr(stderr)
        .spawn()
        .context("KiCad CLI unavailable")?;
    // Logged runs are 3D exports, which are slower and block nothing.
    let limit = Duration::from_secs(if log.is_some() { 300 } else { 120 });
    let t = Instant::now();
    loop {
        if let Some(code) = child.try_wait()? {
            ensure!(code.success(), "KiCad check failed {code}");
            break;
        }
        if t.elapsed() > limit {
            let _ = child.kill();
            let _ = child.wait();
            anyhow::bail!("KiCad timeout")
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Ok(())
}
fn layout_id(key: &str) -> String {
    let s = hash(format!("CircuitForge/layout/{key}"));
    format!(
        "{}-{}-5{}-8{}-{}",
        &s[..8],
        &s[8..12],
        &s[13..16],
        &s[17..20],
        &s[20..32]
    )
}

fn drc(input: &Path, out: &Path) -> Result<Value> {
    check_board(input, out, false)
}
fn check_board(input: &Path, out: &Path, parity: bool) -> Result<Value> {
    let mut flags = vec![
        "pcb",
        "drc",
        "--format",
        "json",
        "--severity-all",
        "--refill-zones",
        "--all-track-errors",
    ];
    if parity {
        flags.push("--schematic-parity");
    }
    // Legacy generated boards may still have KiCad's default ignore severity.
    // Change only a disposable copy for saved-board and manufacturing checks.
    let mut checked = input.to_owned();
    let scratch;
    if board::has_layout_ids(&fs::read_to_string(input)?, layout_id)? {
        let settings: Value =
            serde_json::from_slice(&fs::read(input.with_extension("kicad_pro"))?)?;
        if !quality::COURTYARDS
            .iter()
            .all(|k| settings["board"]["design_settings"]["rule_severities"][*k] == "error")
        {
            scratch = tempfile::tempdir_in(out.parent().context("report directory")?)?;
            tree(
                input.parent().context("board directory")?,
                Some(scratch.path()),
            )?;
            checked = scratch
                .path()
                .join(input.file_name().context("board name")?);
            quality::configure(&checked.with_extension("kicad_pro"), None, true)?;
        }
    }
    kicad(&checked, out, &flags)?;
    let v: Value = serde_json::from_slice(&fs::read(out)?)?;
    ensure!(
        matches!(v["kicad_version"].as_str(), Some("10.0.8" | "10.0.9"))
            && v["source"].as_str() == input.file_name().and_then(|n| n.to_str()),
        "unexpected KiCad release or report source"
    );
    Ok(v)
}
/// Validation summary of KiCad's fill: per-zone settings, region counts and
/// area, plus advisory warnings. Outline and region geometry stay in the scene.
fn zone_report(board_text: &str) -> Result<Value> {
    let mut list = board::zones(board_text)?;
    let total = list.len();
    let mut warnings = vec![];
    for z in &mut list {
        let fill = &z["fill"];
        if fill["polygons"] == 0 {
            warnings.push(json!({"zone":z["id"],"net":z["net"],"kind":"empty_fill"}));
        }
        if fill["unconnected"].as_u64().is_some_and(|n| n > 0) {
            warnings.push(json!({"zone":z["id"],"net":z["net"],"kind":"unconnected_fill","count":fill["unconnected"]}));
        }
        if fill["islands"].as_u64().is_some_and(|n| n > 0) {
            warnings.push(json!({"zone":z["id"],"net":z["net"],"kind":"islands_kept","count":fill["islands"]}));
        }
        for w in warnings
            .iter_mut()
            .rev()
            .take_while(|w| w["zone"] == z["id"])
        {
            w["regions"] = json!(
                fill["regions"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|p| p["connected"] != true || p["island"] == true)
                    .collect::<Vec<_>>()
            );
        }
        let o = z.as_object_mut().unwrap();
        o.remove("outline");
        o["fill"].as_object_mut().unwrap().remove("regions");
    }

    Ok(json!({"refilled":true,"count":total,"zones":list,"warnings":warnings}))
}
fn polarity(file: &Path) -> Result<Vec<Value>> {
    if !fs::read_to_string(file)?.contains("CircuitForge:Battery") {
        return Ok(vec![]);
    }
    let out = file
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("polarity.net");
    kicad(
        file,
        &out,
        &["sch", "export", "netlist", "--format", "kicadsexpr"],
    )?;
    Ok(board::resolved(&fs::read_to_string(out)?)?.polarity())
}
#[derive(Clone)]
pub struct Project {
    root: PathBuf,
    name: String,
    store: PathBuf,
}
impl Project {
    pub fn new(path: &str) -> Result<Self> {
        let path = Path::new(path);
        // A folder, such as a commit or undo output, holds exactly one board.
        let found;
        let path = if path.is_dir() {
            let boards: Vec<_> = fs::read_dir(path)?
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.extension().is_some_and(|x| x == "kicad_pcb") && p.is_file())
                .collect();
            ensure!(
                boards.len() == 1,
                "expected one .kicad_pcb in folder, found {}",
                boards.len()
            );
            found = boards[0].clone();
            found.as_path()
        } else {
            path
        };
        let path = if path
            .extension()
            .is_some_and(|x| x == "kicad_pro" || x == "kicad_sch")
        {
            path.with_extension("kicad_pcb")
        } else {
            path.to_owned()
        }
        .canonicalize()?;
        ensure!(
            path.extension().is_some_and(|x| x == "kicad_pcb") && path.is_file(),
            "expected .kicad_pcb"
        );
        let root = path.parent().unwrap().to_owned();
        let name = path
            .file_name()
            .unwrap()
            .to_str()
            .context("board name")?
            .to_string();
        let store = root
            .parent()
            .context("use a dedicated project folder")?
            .join(".circuitforge");
        ensure!(!root.starts_with(&store), "internal project path");
        Ok(Self { root, name, store })
    }
    pub fn inspect(&self) -> Result<Value> {
        let rev = tree(&self.root, None)?;
        let p = self.root.join(&self.name);
        let mut v = board::inspect(&fs::read_to_string(&p)?)?;
        let mut sheets = vec![];
        for entry in fs::read_dir(&self.root)? {
            let f = entry?.path();
            if f.extension().is_some_and(|x| x == "kicad_sch") {
                sheets.push(json!({"file":f.file_name().unwrap().to_str(),"contents":board::symbols(&fs::read_to_string(f)?)?}))
            }
        }
        sheets.sort_by_key(|x| x["file"].to_string());
        v["schematics"] = json!(sheets);
        v["board"] = json!(self.name);
        v["revision"] = json!(rev);
        v["rules"] = json!({"fab_profile":self.settings()?["circuitforge_fab_profile"],"custom":fs::read_to_string(p.with_extension("kicad_dru")).ok(),"design":self.settings()?["board"]["design_settings"]["rules"],"net_settings":self.settings()?["net_settings"]});
        ensure!(tree(&self.root, None)? == rev, "source changed");
        Ok(v)
    }
    fn settings(&self) -> Result<Value> {
        let p = self.root.join(&self.name).with_extension("kicad_pro");
        if !p.try_exists()? {
            return Ok(Value::Null);
        }
        Ok(serde_json::from_slice(&fs::read(p)?)?)
    }
    fn check(&self, folder: &Path, parity: bool, placed: bool) -> Result<Value> {
        let mut base = folder.join("base");
        // Turn on the same courtyard checks on both sides, without changing
        // the hashed checkpoint or copying candidate dimensions to the baseline.
        if placed {
            let checked = folder.join("checked-base");
            fs::create_dir(&checked)?;
            tree(&base, Some(&checked))?;
            quality::configure(
                &checked.join(&self.name).with_extension("kicad_pro"),
                None,
                true,
            )?;
            base = checked;
        }
        let a = check_board(&base.join(&self.name), &folder.join("before.json"), parity)?;
        let b = check_board(
            &folder.join("candidate").join(&self.name),
            &folder.join("after.json"),
            parity,
        )?;
        let validation = policy::compare(&a, &b)?;
        if placed {
            ensure!(
                !b["ignored_checks"]
                    .as_array()
                    .context("missing DRC coverage")?
                    .iter()
                    .any(|c| quality::COURTYARDS.contains(&c["key"].as_str().unwrap_or(""))),
                "courtyard checks disabled"
            );
        }
        Ok(validation)
    }
    fn lock(&self) -> Result<fs::File> {
        fs::create_dir_all(&self.store)?;
        ensure!(self.store.canonicalize()? == self.store, "invalid store");
        let file = fs::File::options()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(self.store.join("lock"))?;
        file.try_lock().context("project busy")?;
        Ok(file)
    }
    /// One saved sheet with absolute pin positions. Defaults to the root sheet.
    pub fn sheet(&self, file: Option<&str>) -> Result<Value> {
        let rev = tree(&self.root, None)?;
        let root = Path::new(&self.name).with_extension("kicad_sch");
        let file = file.map_or(root.clone(), PathBuf::from);
        ensure!(
            file.components().count() == 1 && file.extension().is_some_and(|x| x == "kicad_sch"),
            "sheet must be a .kicad_sch file name in the project folder"
        );
        let mut v = board::schematic::scene(&fs::read_to_string(self.root.join(&file))?)?;
        for d in v["defs"].as_array_mut().unwrap() {
            d.as_object_mut().unwrap().remove("art");
        }
        ensure!(tree(&self.root, None)? == rev, "changed during read");
        v["file"] = json!(file);
        v["root"] = json!(file == root);
        v["revision"] = json!(rev);
        Ok(v)
    }
    /// Unsaved workspace drafts live beside transactions, outside the
    /// project tree, so saving one never changes the project revision.
    fn draft_file(&self) -> PathBuf {
        let key = hash(format!("{}\n{}", self.root.display(), self.name));
        self.store
            .join("drafts")
            .join(format!("{}.json", &key[..24]))
    }
    /// Save the editor's draft, stamped with the revision it was made on.
    pub fn save_draft(&self, revision: &str, draft: &Value) -> Result<Value> {
        ensure!(
            revision.len() == 64 && revision.bytes().all(|b| b.is_ascii_hexdigit()),
            "invalid revision"
        );
        let text = serde_json::to_string(&json!({
            "version": 1,
            "board": self.name,
            "revision": revision,
            "saved_ms": std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_millis() as u64,
            "draft": draft,
        }))?;
        ensure!(text.len() <= 16 << 20, "draft too large to save");
        let file = self.draft_file();
        let dir = file.parent().unwrap();
        fs::create_dir_all(dir)?;
        let tmp = tempfile::NamedTempFile::new_in(dir)?;
        fs::write(tmp.path(), &text)?;
        tmp.persist(&file).map_err(|e| e.error)?;
        Ok(json!({"saved": true}))
    }
    /// The saved draft, if any, and whether it was made on the current
    /// revision. A stale draft is reported, never merged.
    pub fn load_draft(&self) -> Result<Value> {
        let text = match fs::read_to_string(self.draft_file()) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Ok(json!({"found": false}));
            }
            Err(e) => return Err(e.into()),
        };
        let mut v: Value = serde_json::from_str(&text).context("unreadable saved draft")?;
        ensure!(
            v["version"] == 1 && v["board"] == self.name.as_str(),
            "unrecognised saved draft"
        );
        let current = tree(&self.root, None)?;
        v["current"] = json!(current);
        v["stale"] = json!(v["revision"] != current.as_str());
        v["found"] = json!(true);
        Ok(v)
    }
    pub fn discard_draft(&self) -> Result<Value> {
        match fs::remove_file(self.draft_file()) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(json!({"discarded": true})),
        }
    }
    /// Footprints with absolute pad centres, tracks and vias.
    pub fn board(&self) -> Result<Value> {
        let rev = tree(&self.root, None)?;
        let mut v = board::pads(&fs::read_to_string(self.root.join(&self.name))?)?;
        ensure!(tree(&self.root, None)? == rev, "changed during read");
        v["revision"] = json!(rev);
        Ok(v)
    }
    fn export_path(parent: &Path, tx: &str, undo: bool) -> PathBuf {
        let folder = parent.file_name().unwrap().to_string_lossy();
        let base = folder.split(".cf-export-").next().unwrap();
        parent.with_file_name(format!(
            "{base}.cf-export-{}{}",
            &tx[..16],
            if undo { "-undo" } else { "" }
        ))
    }

    // Follow tickets backwards. Old nested exports also encode their ancestors
    // in the name, including for copied projects without a transaction store.
    fn forward_to(&self, next: &Self) -> Result<bool> {
        if self.root.parent() != next.root.parent()
            || self.name != next.name
            || self.root == next.root
        {
            return Ok(false);
        }
        let from = self.root.file_name().unwrap().to_string_lossy();
        let mut cursor = next.root.clone();
        let mut seen = std::collections::HashSet::new();
        while seen.insert(cursor.clone()) {
            let folder = cursor.file_name().unwrap().to_string_lossy();
            if folder.starts_with(&format!("{from}.cf-export-")) {
                return Ok(true);
            }
            let Some((_, suffix)) = folder.rsplit_once(".cf-export-") else {
                break;
            };
            let prefix = suffix.strip_suffix("-undo").unwrap_or(suffix);
            if prefix.len() != 16 || !prefix.bytes().all(|v| v.is_ascii_hexdigit()) {
                break;
            }
            let mut matches = fs::read_dir(&self.store)?
                .filter_map(Result::ok)
                .filter_map(|e| e.file_name().into_string().ok())
                .filter(|s| {
                    s.len() == 64
                        && s.starts_with(prefix)
                        && s.bytes().all(|b| b.is_ascii_hexdigit())
                });
            let Some(tx) = matches.next() else { break };
            if matches.next().is_some() {
                break;
            }
            let dir = self.store.join(&tx);
            let bytes = fs::read(dir.join("ticket.json"))?;
            let t: Value = serde_json::from_slice(&bytes)?;
            let undo = prefix != suffix;
            if hash(bytes) != tx
                || t["board"] != self.name
                || fs::read_to_string(dir.join(if undo { "undo" } else { "commit" }))? != tx
            {
                break;
            }
            let parent = PathBuf::from(t["project"].as_str().context("ticket parent")?);
            if parent.parent() != self.root.parent()
                || Self::export_path(&parent, &tx, undo) != cursor
            {
                break;
            }
            if parent == self.root {
                return Ok(true);
            }
            cursor = parent;
        }
        Ok(false)
    }

    /// Rebind to an export of this project, as produced by a commit or undo.
    pub fn open_export(&self, path: &str) -> Result<Self> {
        let next = Self::new(path)?;
        ensure!(
            self.forward_to(&next)?,
            "only exports of the bound project can be opened"
        );
        Ok(next)
    }
    /// View-only: any version of the same project (the original folder or any
    /// export chain grown from it), so a follower can track an agent that
    /// restarted. Writes never use this; cf_open keeps the forward-only rule.
    pub fn open_family(&self, path: &str) -> Result<Self> {
        let next = Self::new(path)?;
        let base = |p: &Path| {
            p.file_name().map(|s| {
                s.to_string_lossy()
                    .split(".cf-export-")
                    .next()
                    .unwrap_or("")
                    .to_owned()
            })
        };
        ensure!(
            next.root.parent() == self.root.parent()
                && next.name == self.name
                && base(&next.root).is_some()
                && base(&next.root) == base(&self.root),
            "only versions of the open project can be followed"
        );
        Ok(next)
    }
    pub fn path(&self) -> PathBuf {
        self.root.join(&self.name)
    }
    pub fn scene(&self) -> Result<Value> {
        let mut model = self.inspect()?;
        let data = fs::read_to_string(self.root.join(&self.name))?;
        let root = Path::new(&self.name).with_extension("kicad_sch");
        model["library"] = json!(board::schematic::library()?);
        for sheet in model["schematics"].as_array_mut().unwrap() {
            let name = sheet["file"]
                .as_str()
                .context("invalid schematic name")?
                .to_owned();
            sheet["root"] = json!(Path::new(&name) == root);
            sheet["contents"] =
                board::schematic::scene(&fs::read_to_string(self.root.join(name))?)?;
        }
        ensure!(
            tree(&self.root, None)? == model["revision"],
            "changed during load"
        );
        model["scene"] = board::scene(&data)?;
        model["path"] = json!(self.root.join(&self.name));
        Ok(model)
    }
    pub fn electrical(
        &self,
        rev: &str,
        query: &str,
        filter: Option<&str>,
        offset: usize,
    ) -> Result<Value> {
        let _guard = self.lock()?;
        let temp = tempfile::tempdir_in(&self.store)?;
        let base = temp.path().join("base");
        fs::create_dir(&base)?;
        ensure!(
            tree(&self.root, Some(&base))? == rev && tree(&base, None)? == rev,
            "stale revision"
        );
        let file = base.join(&self.name).with_extension("kicad_sch");
        ensure!(file.is_file(), "No matching root schematic in this project");
        let out = temp.path().join("report.json");
        let mut result = if query == "erc" {
            kicad(
                &file,
                &out,
                &["sch", "erc", "--format", "json", "--severity-all"],
            )?;
            let report: Value = serde_json::from_slice(&fs::read(out)?)?;
            ensure!(
                report["$schema"] == "https://schemas.kicad.org/erc.v1.json"
                    && matches!(report["kicad_version"].as_str(), Some("10.0.8" | "10.0.9"))
                    && report["source"].as_str() == file.file_name().and_then(|n| n.to_str()),
                "unsupported ERC report"
            );
            let mut findings = vec![];
            let mut errors = 0;
            for sheet in report["sheets"].as_array().context("missing sheets")? {
                for v in sheet["violations"]
                    .as_array()
                    .context("missing violations")?
                {
                    let mut finding = v.clone();
                    finding["sheet"] = sheet["path"].clone();
                    if v["severity"] == "error" {
                        errors += 1;
                    }
                    findings.push(finding)
                }
            }
            ensure!(offset <= findings.len(), "invalid offset");
            let end = (offset + 50).min(findings.len());
            json!({"polarity":polarity(&file)?,"errors":errors,"total":findings.len(),"next":(end<findings.len()).then_some(end),"items":findings[offset..end],"ignored":report["ignored_checks"],"kicad":report["kicad_version"]})
        } else {
            kicad(
                &file,
                &out,
                &["sch", "export", "netlist", "--format", "kicadsexpr"],
            )?;
            let mut netlist = board::resolved(&fs::read_to_string(out)?)?;
            let polarity = netlist.polarity();
            let count = netlist.components.len();
            if let Some(key) = filter {
                netlist
                    .signals
                    .retain(|n| n.name == key || n.pins.iter().any(|p| p.reference == key));
            }
            ensure!(offset <= netlist.signals.len(), "invalid offset");
            let end = (offset + 15).min(netlist.signals.len());
            let page = &netlist.signals[offset..end];
            let refs = page
                .iter()
                .flat_map(|n| n.pins.iter().map(|p| p.reference.as_str()))
                .collect::<std::collections::HashSet<_>>();
            let components = netlist
                .components
                .iter()
                .filter(|p| {
                    refs.contains(p.reference.as_str()) && filter.is_none_or(|k| k == p.reference)
                })
                .collect::<Vec<_>>();
            json!({"polarity":polarity,"sheets":netlist.sheets,"components":components,"component_count":count,"total":netlist.signals.len(),"items":page,"next":(end<netlist.signals.len()).then_some(end)})
        };
        ensure!(
            tree(&base, None)? == rev && tree(&self.root, None)? == rev,
            "project changed during analysis"
        );
        result["revision"] = json!(rev);
        Ok(result)
    }
    pub fn baseline(&self, revision: &str) -> Result<Value> {
        let _guard = self.lock()?;
        ensure!(!self.settings()?.is_null(), "missing project settings");
        let temp = tempfile::tempdir_in(&self.store)?;
        let base = temp.path().join("base");
        fs::create_dir(&base)?;
        ensure!(
            tree(&self.root, Some(&base))? == revision && tree(&base, None)? == revision,
            "stale revision"
        );
        let report = drc(&base.join(&self.name), &temp.path().join("before.json"))?;
        ensure!(
            tree(&base, None)? == revision && tree(&self.root, None)? == revision,
            "project changed during validation"
        );
        let mut validation = policy::compare(&report, &report)?;
        let file = base.join(&self.name);
        let mut text = fs::read_to_string(&file)?;
        let model = board::inspect(&text)?;
        let zones = model["zones"].as_u64().unwrap_or(0) > 0;
        if zones {
            self.refill(temp.path(), &base)?;
            text = fs::read_to_string(&file)?
        }
        quality::review(
            &text,
            &mut validation,
            None,
            &report,
            &serde_json::from_slice(&fs::read(file.with_extension("kicad_pro"))?)?,
            &model,
            zones,
        )?;
        quality::review_loads(&text, &mut validation, &self.loads())?;
        ensure!(
            tree(&self.root, None)? == revision,
            "project changed during review"
        );
        Ok(json!({"revision":revision,"validation":validation}))
    }
    fn populate(
        &self,
        base: &Path,
        placements: &[board::Placement],
        donor: bool,
    ) -> Result<(String, Vec<Value>)> {
        let board_path = base.join(&self.name);
        let file = board_path.with_extension("kicad_sch");
        let out = base.parent().unwrap().join("layout.net");
        kicad(
            &file,
            &out,
            &["sch", "export", "netlist", "--format", "kicadsexpr"],
        )?;
        board::populate_with_edges(
            &if donor {
                include_str!("../core/src/board/legacy_blank.kicad_pcb").into()
            } else {
                fs::read_to_string(board_path)?
            },
            &fs::read_to_string(file)?,
            &fs::read_to_string(out)?,
            placements,
            footprint,
            layout_id,
        )
    }
    pub fn layout(&self, rev: &str, placements: &[board::Placement]) -> Result<Value> {
        let _guard = self.lock()?;
        let t = tempfile::tempdir_in(&self.store)?;
        let base = t.path().join("base");
        fs::create_dir(&base)?;
        ensure!(tree(&self.root, Some(&base))? == rev, "stale revision");
        let (text, edges) = self.populate(&base, placements, false)?;
        ensure!(
            tree(&base, None)? == rev && tree(&self.root, None)? == rev,
            "source changed"
        );
        let fitted = board::resize(&text, &board::BoardSize::default(), &edges, uuid)?;
        let mut data = board::inspect(&fitted)?;
        data["scene"] = board::scene(&fitted)?;
        data["pads"] = board::pads(&text)?;
        data["edges"] = json!(edges);
        data["digest"] = json!(hash(&text));
        Ok(data)
    }
    pub fn preview(&self, m: Move) -> Result<Value> {
        self.batch(vec![m])
    }
    pub fn batch(&self, moves: Vec<Move>) -> Result<Value> {
        let revision = moves.first().context("empty batch")?.revision.clone();
        self.draft(Draft {
            board: None,
            fab_profile: None,
            autoroute: None,
            sync_pcb: false,
            layout: None,
            placements: vec![],
            revision,
            moves,
            routes: vec![],
            copper: board::CopperEdit::default(),
            sheets: vec![],
            zones: vec![],
        })
    }
    pub fn draft(&self, d: Draft) -> Result<Value> {
        self.draft_with_preview(d, |_, _, _| {})
    }
    pub fn draft_with_preview(
        &self,
        d: Draft,
        mut preview: impl FnMut(&str, &Project, bool),
    ) -> Result<Value> {
        let Draft {
            board,
            fab_profile,
            autoroute,
            sync_pcb,
            layout,
            placements,
            revision,
            moves,
            mut routes,
            copper: copper_edit,
            sheets,
            mut zones,
        } = d;
        ensure!(
            placements.is_empty() || layout.is_some(),
            "placements require layout"
        );
        let placements = placements.as_slice();
        ensure!(
            !sync_pcb
                || (board.is_none()
                    && layout.is_none()
                    && moves.is_empty()
                    && routes.is_empty()
                    && copper_edit.is_empty()
                    && zones.is_empty()),
            "review PCB sync separately from copper edits"
        );
        ensure!(
            autoroute.is_none() || (!sync_pcb && sheets.is_empty() && routes.is_empty()),
            "autoroute requires a separate PCB draft"
        );
        let count = usize::from(
            board.is_some()
                || fab_profile.is_some()
                || layout.is_some()
                || sync_pcb
                || autoroute.is_some(),
        ) + moves.len()
            + routes.len()
            + copper_edit.len()
            + zones.len()
            + sheets
                .iter()
                .map(|s| {
                    s.symbols.len()
                        + s.wires.len()
                        + s.remove.len()
                        + s.junctions.len()
                        + s.paths.len()
                        + s.connect.len()
                        + s.labels.len()
                        + s.no_connect.len()
                })
                .sum::<usize>();
        ensure!((1..=1024).contains(&count), "empty or oversized draft");
        let issues = sheets
            .iter()
            .flat_map(|s| &s.symbols)
            .filter_map(|a| a.checked().err().map(|e| format!("{}: {e}", a.reference)))
            .collect::<Vec<_>>();
        ensure!(issues.is_empty(), "{}", issues.join(", "));
        ensure!(moves.len() <= 128, "too many moves");
        let mut ids = std::collections::HashSet::new();
        ensure!(
            moves
                .iter()
                .all(|x| x.revision == revision && ids.insert(&x.id)),
            "mixed revisions or duplicate IDs"
        );
        let _guard = self.lock()?;
        ensure!(!self.settings()?.is_null(), "missing project settings");
        let t = tempfile::tempdir_in(&self.store)?;
        let dir = t.path();
        let base = dir.join("base");
        let candidate = dir.join("candidate");
        fs::create_dir(&base)?;
        fs::create_dir(&candidate)?;
        ensure!(tree(&self.root, Some(&base))? == revision, "stale revision");
        ensure!(tree(&base, Some(&candidate))? == revision, "copy mismatch");
        let p = candidate.join(&self.name);
        let mut edges = vec![];
        let src = if let Some(digest) = &layout {
            ensure!(
                sheets.is_empty(),
                "Export and reopen the schematic before generating the PCB"
            );
            let (text, report) = self.populate(&base, placements, false)?;
            edges = report;
            ensure!(hash(&text) == *digest, "starter layout changed");
            text
        } else {
            fs::read_to_string(&p)?
        };
        let placed_by_cf = layout.is_some() || sync_pcb || board::has_layout_ids(&src, layout_id)?;
        let settings =
            quality::configure(&p.with_extension("kicad_pro"), fab_profile, placed_by_cf)?;
        let src = if let Some(profile) = fab_profile {
            ensure!(
                !sync_pcb,
                "apply fabrication profiles separately from PCB sync"
            );
            ensure!(
                autoroute
                    .as_ref()
                    .and_then(|a| a.copper_layers)
                    .is_none_or(|n| n == profile.layers()),
                "autoroute layer count conflicts with fabrication profile"
            );
            board::router::expand_stack(&src, profile.layers())?
        } else {
            src
        };
        let src = board::edit_copper(&src, &copper_edit, uuid)?;
        let poses = moves
            .iter()
            .map(|m| (m.id.as_str(), [m.x_nm, m.y_nm], m.turns))
            .collect::<Vec<_>>();
        let mut routing = Value::Null;
        let mut routed_vias = vec![];
        let mut placed = board::edit_pcb(&src, &poses, &[], &[], uuid)?;
        if board.is_some() || layout.is_some() {
            placed = board::resize(
                &placed,
                board.as_ref().unwrap_or(&board::BoardSize::default()),
                &edges,
                uuid,
            )?;
        }
        let inset = (settings["board"]["design_settings"]["rules"]["min_copper_edge_clearance"]
            .as_f64()
            .unwrap_or(0.5)
            * 1e6)
            .ceil() as i64;
        board::default_zones(&placed, &mut zones, inset)?;
        let updated = if let Some(options) = &autoroute {
            let placed = if let Some(count) = options.copper_layers {
                board::router::expand_stack(&placed, count)?
            } else {
                placed
            };

            let (placed, copper, report) = autoroute::run(&placed, &settings, options, uuid)?;
            let with_vias = copper.with_vias(&placed, uuid)?;
            routes = copper.routes;
            routed_vias = copper.vias;
            zones.extend(copper.zones);
            routing = report;
            board::edit_pcb(&with_vias, &[], &routes, &zones, uuid)?
        } else {
            board::edit_pcb(&placed, &[], &routes, &zones, uuid)?
        };
        let model = board::inspect(&updated)?;
        ensure!(
            moves.iter().all(|m| model["footprints"]
                .as_array()
                .unwrap()
                .iter()
                .any(|x| x["id"] == m.id && x["xy_nm"] == json!([m.x_nm, m.y_nm]))),
            "pose verification failed"
        );
        fs::write(p, &updated)?;
        let sch = Path::new(&self.name).with_extension("kicad_sch");
        let mut changed = std::collections::HashSet::new();
        for op in &sheets {
            ensure!(
                changed.insert(&op.file)
                    && fs::read_dir(&base)?
                        .flatten()
                        .any(|e| e.file_name().to_str() == Some(&op.file)
                            && e.path().extension().is_some_and(|x| x == "kicad_sch")
                            && e.path().is_file()),
                "unknown or duplicate sheet"
            );
            let path = candidate.join(&op.file);
            let text = fs::read_to_string(&path)?;
            let external = catalog::definitions(
                op.symbols
                    .iter()
                    .filter(|a| a.id.is_none())
                    .map(|a| a.lib.as_str()),
            )?;
            let edited = board::schematic::edit_with(
                &text,
                op,
                sch.file_stem().unwrap().to_str().context("project name")?,
                Path::new(&op.file) == sch,
                uuid,
                &external,
                footprint,
            )?;
            fs::write(path, edited)?;
        }
        let mut diff = Value::Null;
        if sync_pcb {
            let donor = self.populate(&candidate, &[], true)?.0;
            let removed = sheets
                .iter()
                .filter(|s| Path::new(&s.file) == sch)
                .flat_map(|s| s.remove.iter().cloned())
                .collect();
            let (merged, changes) = board::synchronize(&updated, &donor, &removed)?;
            diff = changes;
            fs::write(candidate.join(&self.name), merged)?;
        }
        let copper = board.is_some()
            || fab_profile.is_some()
            || autoroute.is_some()
            || sync_pcb
            || layout.is_some()
            || !routes.is_empty()
            || !copper_edit.is_empty()
            || !moves.is_empty()
            || !zones.is_empty();
        let staged = Project {
            root: candidate.clone(),
            name: self.name.clone(),
            store: self.store.clone(),
        };
        // Outlines first, so a follower sees the zones while KiCad fills them.
        preview(&revision, &staged, copper);
        let refilled = model["zones"].as_u64().is_some_and(|n| n > 0);
        if refilled {
            self.refill(dir, &candidate)?;
            preview(&revision, &staged, copper);
        }
        let digest = tree(&candidate, None)?;
        ensure!(digest != revision, "empty draft");
        let mut check = self.check(dir, sync_pcb, placed_by_cf)?;
        let checked_text = fs::read_to_string(candidate.join(&self.name))?;
        quality::review(
            &checked_text,
            &mut check,
            Some(&serde_json::from_slice(&fs::read(
                dir.join("before.json"),
            )?)?),
            &serde_json::from_slice(&fs::read(dir.join("after.json"))?)?,
            &settings,
            &model,
            refilled,
        )?;
        let loads = self.loads();
        if !loads.is_empty() {
            quality::review_loads(&checked_text, &mut check, &loads)?;
        }
        if !edges.is_empty() {
            check["edges"] = json!(edges);
        }
        if autoroute.is_some() {
            check["autoroute"] = routing;
            if check["unrouted"] != 0 {
                check["allowed"] = json!(false);
            }
        }
        if sync_pcb {
            check["pcb_diff"] = diff;
        }

        if !routes.is_empty() {
            let warnings: Vec<_> = routes
                .iter()
                .enumerate()
                .flat_map(|(i, r)| r.feedback(i))
                .take(101)
                .collect();
            check["route_feedback"] = json!({"warnings":&warnings[..warnings.len().min(100)], "truncated": warnings.len()>100});
            let mut transitions = vec![];
            for (index, route) in routes.iter().enumerate() {
                let mut from = route.layer.as_str();
                for via in &route.vias {
                    let to = if from == "F.Cu" { "B.Cu" } else { "F.Cu" };
                    transitions.push(json!({"route":index,"net":route.net,"xy_nm":route.points[via.point],"from":from,"to":to,"size_nm":via.size_nm,"drill_nm":via.drill_nm}));
                    from = to;
                }
            }
            check["transitions"] = json!(transitions);
        }
        if !sheets.is_empty() {
            let report = |folder: &Path, name: &str| -> Result<Value> {
                let out = dir.join(name);
                let root = folder.join(&sch);
                ensure!(root.is_file(), "matching root schematic required");
                kicad(
                    &root,
                    &out,
                    &["sch", "erc", "--format", "json", "--severity-all"],
                )?;
                let v: Value = serde_json::from_slice(&fs::read(out)?)?;
                ensure!(
                    v["source"] == json!(sch) && v["kicad_version"] == check["kicad"],
                    "invalid ERC source or version"
                );
                Ok(v)
            };
            let before = report(&base, "before-erc.json")?;
            let after = report(&candidate, "after-erc.json")?;
            let erc = policy::compare_erc(&before, &after)?;
            // Limit edits to sheets reached through the checked hierarchy.
            for op in &sheets {
                if Path::new(&op.file) != sch {
                    let scene = board::schematic::scene(&fs::read_to_string(base.join(&sch))?)?;
                    let mut instances = scene["annotations"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .filter(|a| a["file"] == op.file);
                    let id = instances
                        .next()
                        .context("only direct child sheets supported")?["id"]
                        .as_str()
                        .context("missing sheet ID")?;
                    ensure!(
                        instances.next().is_none()
                            && after["sheets"]
                                .as_array()
                                .unwrap()
                                .iter()
                                .any(|s| s["uuid_path"]
                                    .as_str()
                                    .unwrap_or("")
                                    .split('/')
                                    .any(|x| x == id)),
                        "unverified or repeated sheet instance"
                    );
                }
            }
            check["allowed"] = json!(check["allowed"] == true && erc["allowed"] == true);
            check["erc"] = erc;
            check["polarity"] = json!(polarity(&candidate.join(&sch))?);
        }
        let id = moves.first().map(|x| &x.id);
        let xy = moves.first().map(|x| [x.x_nm, x.y_nm]);
        ensure!(
            tree(&base, None)? == revision
                && tree(&self.root, None)? == revision
                && tree(&candidate, None)? == digest,
            "project changed during validation"
        );
        let ticket = json!({"outline":board,"fab_profile":fab_profile,"autoroute":autoroute,"routed_vias":routed_vias,"sync_pcb":sync_pcb,"layout":layout,"placements":placements,"moves":moves,"sheets":sheets,"routes":routes,"copper":copper_edit,"zones":zones,"attempt":dir.file_name().unwrap().to_str(),"project":self.root,"board":self.name,"revision":revision,"digest":digest,"id":id,"xy_nm":xy,"validation":check});
        let bytes = serde_json::to_vec(&ticket)?;
        let tx = hash(&bytes);
        fs::write(dir.join("ticket.json"), bytes)?;
        if !self.store.join(&tx).exists() {
            fs::rename(dir, self.store.join(&tx))?;
        }
        Ok(
            json!({"transaction":tx,"digest":digest,"validation":check,"id":id,"xy_nm":xy,"published":false}),
        )
    }
    /// Fill zones with KiCad on a scratch copy and keep only the computed fill,
    /// so the candidate, its digest, previews and exports carry the real result.
    fn refill(&self, dir: &Path, candidate: &Path) -> Result<()> {
        let fill = dir.join("fill");
        fs::create_dir(&fill)?;
        tree(candidate, Some(&fill))?;
        let board_file = fill.join(&self.name);
        kicad(
            &board_file,
            &dir.join("fill.json"),
            &[
                "pcb",
                "drc",
                "--format",
                "json",
                "--refill-zones",
                "--save-board",
            ],
        )?;
        let filled = fs::read_to_string(&board_file)?;
        let path = candidate.join(&self.name);
        let text = board::refill(&fs::read_to_string(&path)?, &filled)?;
        fs::write(path, text)?;
        fs::remove_dir_all(&fill)?;
        fs::remove_file(dir.join("fill.json"))?;
        Ok(())
    }
    pub fn transaction(&self, tx: &str, action: &str, digest: &str) -> Result<Value> {
        let _guard = self.lock()?;
        ensure!(
            tx.len() == 64 && tx.bytes().all(|x| x.is_ascii_hexdigit()),
            "invalid transaction"
        );
        let dir = self.store.join(tx);
        let bytes = fs::read(dir.join("ticket.json"))?;
        ensure!(hash(&bytes) == tx, "ticket modified");
        let ticket: Value = serde_json::from_slice(&bytes)?;
        ensure!(
            ticket["project"] == json!(self.root) && ticket["board"] == self.name,
            "different project"
        );
        let undo = action == "undo";
        if self.is_live() {
            return self.live_transaction(&dir, tx, action, digest, &ticket);
        }
        let mut target = Self::export_path(&self.root, tx, undo);
        let action_key = if undo { "undo" } else { "commit" };
        if dir.join(format!("{action_key}.intent")).exists() || dir.join(action_key).exists() {
            let legacy = self.root.with_file_name(format!(
                "{}.cf-export-{}{}",
                self.root.file_name().unwrap().to_string_lossy(),
                &tx[..16],
                if undo { "-undo" } else { "" }
            ));
            if legacy.exists() {
                target = legacy
            }
        }
        let aborted = dir.join("aborted");
        if action == "status" || action == "validate" {
            if action == "validate" {
                ensure!(
                    !aborted.exists()
                        && tree(&dir.join("candidate"), None)? == ticket["digest"]
                        && tree(&self.root, None)? == ticket["revision"],
                    "expired or modified preview"
                );
            }
            return Ok(
                json!({"preview":ticket,"aborted":aborted.exists(),"export_exists":target.exists()}),
            );
        }
        if action == "abort" {
            ensure!(!target.exists(), "already published");
            fs::write(aborted, b"aborted")?;
            return Ok(json!({"aborted":true}));
        }
        ensure!(action == "commit" || undo, "unknown action");
        ensure!(
            !aborted.exists() && ticket["digest"] == digest,
            "aborted or incorrect digest"
        );
        ensure!(
            ticket["validation"]["allowed"] == true,
            "validation rejected"
        );
        let expected = if undo {
            &ticket["revision"]
        } else {
            &ticket["digest"]
        };
        let mark = dir.join(action);
        let receipt = json!({"parent":self.root,"transaction":tx,"digest":expected});
        if undo {
            ensure!(dir.join("commit").exists(), "no commit")
        }
        if target.try_exists()? {
            ensure!(
                (mark.exists() || dir.join(format!("{action}.intent")).exists())
                    && tree(&target, None)? == *expected,
                "output conflict"
            );
            if !mark.exists() {
                fs::write(mark, tx)?;
            }
            return Ok(json!({"output":target,"receipt":receipt,"replayed":true}));
        }
        ensure!(
            tree(&self.root, None)? == ticket["revision"],
            "stale revision"
        );
        let temp = tempfile::tempdir_in(&self.store)?;
        let src = dir.join(if undo { "base" } else { "candidate" });
        ensure!(
            tree(&src, Some(temp.path()))? == *expected,
            "staged project changed"
        );
        ensure!(
            tree(temp.path(), None)? == *expected && tree(&self.root, None)? == ticket["revision"],
            "stale input or export"
        );
        fs::write(dir.join(format!("{action}.intent")), tx)?;
        ensure!(!target.try_exists()?, "destination exists");
        #[cfg(target_os = "linux")]
        rustix::fs::renameat_with(
            rustix::fs::CWD,
            temp.path(),
            rustix::fs::CWD,
            &target,
            rustix::fs::RenameFlags::NOREPLACE,
        )
        .context(
            "Atomic no-replace export failed. Use a native Linux filesystem with renameat2 support",
        )?;
        #[cfg(not(target_os = "linux"))]
        fs::rename(temp.path(), &target)?;
        ensure!(
            tree(&target, None)? == *expected,
            "output verification failed"
        );
        fs::write(mark, tx)?;
        Ok(json!({"output":target,"receipt":receipt,"published":true,"restored_checkpoint":undo}))
    }
}

#[cfg(test)]
mod package_tests {
    use super::*;

    #[test]
    #[ignore = "requires KiCad 10 standard libraries"]
    fn installed_packages() -> Result<()> {
        let blank = include_str!("../samples/Blank/Blank.kicad_pcb");
        let source = include_str!("../samples/Blank/Blank.kicad_sch");
        let library = board::schematic::library()?;
        assert_eq!(library.len(), 15);
        let resistor = library
            .iter()
            .find(|d| d["lib"] == "CircuitForge:Resistor")
            .unwrap();
        let forty = vec![resistor.clone(); 40];
        for group in library.chunks(8).chain([forty.as_slice()]) {
            let mut symbols = vec![];
            let mut components = String::new();
            let mut nets = [String::new(), String::new()];
            for (i, d) in group.iter().enumerate() {
                let r = format!("{}{}", d["prefix"].as_str().unwrap(), i + 1);
                symbols.push(json!({"lib":d["lib"],"reference":r,"value":d["value"],"angle":0,"xy":[25400000*(1+i%8),25400000*(1+i/8)]}));
                for p in d["pins"].as_array().unwrap() {
                    let n = p["number"].as_str().unwrap();
                    nets[n.parse::<usize>()? % 2].push_str(&format!("(node (ref {r})(pin {n}))"));
                }
            }
            let op = serde_json::from_value(json!({"file":"Blank.kicad_sch","symbols":symbols}))?;
            let sch = board::schematic::edit(source, &op, "Blank", true, uuid)?;
            let scene = board::schematic::scene(&sch)?;
            for s in scene["symbols"].as_array().unwrap() {
                let part = s["lib"].as_str().unwrap().split_once(':').unwrap().1;
                components.push_str(&format!(
                    "(comp (ref {})(libsource (lib CircuitForge)(part {part}))(tstamps {}))",
                    s["ref"], s["id"]
                ));
            }
            let netlist = format!(
                "(export (version E)(design (sheet (name /)))(components {components})(nets (net (name A){})(net (name B){})))",
                nets[0], nets[1]
            );
            let pcb = board::populate(blank, &sch, &netlist, &[], footprint, |_| uuid().unwrap())?;
            let data = board::pads(&pcb)?;
            assert_eq!(data["footprints"].as_array().unwrap().len(), group.len());
            for f in data["footprints"].as_array().unwrap() {
                let d = group
                    .iter()
                    .find(|d| d["footprint"] == f["library"])
                    .unwrap();
                for p in f["pads"].as_array().unwrap() {
                    let number = p["number"].as_str().unwrap();
                    assert_eq!(d["pin_to_pad"][number], number);
                    assert_eq!(p["net"], ["A", "B"][number.parse::<usize>()? % 2]);
                }
            }
            let t = tempfile::tempdir()?;
            let dir = t.path().join("board");
            fs::create_dir(&dir)?;
            let path = dir.join("Blank.kicad_pcb");
            fs::write(&path, pcb)?;
            let v = drc(&path, &t.path().join("check.json"))?;
            assert!(!v["unconnected_items"].as_array().unwrap().is_empty());
            assert!(
                v["violations"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .all(|issue| issue["type"] != "courtyards_overlap")
            );
            assert!(
                board::populate(
                    blank,
                    &sch,
                    &netlist,
                    &[],
                    |key| Ok(footprint(key)?.replace("(pad \"2\"", "(pad \"1\"")),
                    |_| uuid().unwrap()
                )
                .is_err()
            );
        }
        Ok(())
    }
}

#[cfg(test)]
mod draft_tests {
    use super::*;

    #[test]
    fn drafts_are_revision_stamped_and_outside_the_tree() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().join("Divider");
        fs::create_dir(&root)?;
        for f in fs::read_dir("samples/Divider")? {
            let f = f?;
            if f.file_type()?.is_file() {
                fs::copy(f.path(), root.join(f.file_name()))?;
            }
        }
        let p = Project::new(root.join("Divider.kicad_pcb").to_str().unwrap())?;
        assert_eq!(p.load_draft()?["found"], false);
        let rev = tree(&p.root, None)?;
        assert!(p.save_draft("not-a-revision", &json!({})).is_err());
        p.save_draft(&rev, &json!({"labels": ["Set R1"]}))?;
        // Saving a draft never changes the project revision.
        assert_eq!(tree(&p.root, None)?, rev);
        let v = p.load_draft()?;
        assert_eq!(
            (v["found"].clone(), v["stale"].clone()),
            (json!(true), json!(false))
        );
        assert_eq!(v["draft"]["labels"][0], "Set R1");
        fs::write(root.join("notes.txt"), "changed")?;
        assert_eq!(p.load_draft()?["stale"], true);
        p.discard_draft()?;
        p.discard_draft()?;
        assert_eq!(p.load_draft()?["found"], false);
        Ok(())
    }
}
