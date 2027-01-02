use anyhow::{Context, Result, ensure};
use circuitforge_core::{board, policy};
pub(crate) mod archive;
mod autoroute;
mod catalog;
pub mod examples;
mod feed;
mod import;
mod kicad;
mod spice;
pub use feed::{reasons, summarize};
use kicad::{CANCELLED, check_board, kicad, newer_kicad, run_kicad, supported};
pub use kicad::{begin, cancel, cli, progress};
pub use spice::serve as spice;
mod live;
mod manufacturing;
mod model3d;
pub mod quality;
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
    /// Put the part on the other side of the board.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub flip: bool,
    #[serde(default)]
    pub tracks: Tracks,
}
/// What happens to the tracks and vias on a moved part.
#[derive(Clone, Copy, Default, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Tracks {
    #[default]
    Follow,
    Keep,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Draft {
    #[serde(default)]
    pub board: Option<board::BoardSize>,
    #[serde(default)]
    pub fab_profile: Option<String>,
    #[serde(default)]
    pub autoroute: Option<autoroute::Options>,
    #[serde(default)]
    pub sync_pcb: bool,
    #[serde(default)]
    pub layout: Option<String>,
    #[serde(default)]
    pub placements: Vec<board::Placement>,
    /// References a layout leaves for later, as cf_layout listed them.
    #[serde(default)]
    pub not_placed: std::collections::BTreeSet<String>,
    /// Changes the user agreed to, such as another board outline.
    #[serde(default)]
    pub accept: Vec<String>,
    pub revision: String,
    pub moves: Vec<Move>,
    pub routes: Vec<board::Route>,
    #[serde(default)]
    pub copper: board::CopperEdit,
    pub sheets: Vec<board::schematic::SheetEdit>,
    #[serde(default)]
    pub zones: Vec<board::Zone>,
    /// Make tracks that climb in tiny steps plain: true for all saved ones, false
    /// for none. Without it only the tracks this draft adds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub straighten: Option<bool>,
    /// Set by `amend`: the placements may differ from the earlier layout.
    #[serde(skip)]
    pub layout_again: bool,
}
/// The files on disk are not the ones the caller read. The editor reloads on this
/// text (ui/app.js) and agents are told to inspect again (src/api.rs).
pub const CHANGED: &str = "The project files changed since they were last read. Read the project again and repeat this step";
/// Where a project keeps the board outline that was asked for.
const OUTLINE: &str = "circuitforge_outline";
/// The kind of finding for another outline, and what `accept` calls it.
const OUTLINE_CHANGED: &str = "outline_changed";
/// More copper layers than the saved board. They cost money, so the user decides.
const LAYERS_ADDED: &str = "layers_added";
/// Findings only the user can accept.
const ACCEPT: [&str; 2] = [OUTLINE_CHANGED, LAYERS_ADDED];
const NOT_SAVED: &str = "This draft changes the board outline the user asked for, so it is not saved. Ask the user first";
/// Drafts with errors are saved too. Records of older versions only say `allowed`.
fn savable(check: &Value) -> bool {
    check["can_save"]
        .as_bool()
        .unwrap_or(check["allowed"] == true)
}
/// The state after a save in words, such as "5 errors and 12 open connections".
pub fn left_open(state: &Value) -> Option<String> {
    let n = |k: &str| state[k].as_u64().unwrap_or(0);
    let count = |n: u64, one: &str| match n {
        0 => None,
        1 => Some(format!("1 {one}")),
        _ => Some(format!("{n} {one}s")),
    };
    let parts: Vec<_> = [
        count(n("drc_errors") + n("erc_errors"), "error"),
        count(n("unrouted"), "open connection"),
    ]
    .into_iter()
    .flatten()
    .collect();
    (!parts.is_empty()).then(|| parts.join(" and "))
}
fn outline_name(round: bool, [w, h]: [i64; 2]) -> String {
    let mm = |v: i64| (v as f64 / 1e6).to_string();
    if round {
        format!("a round board of {} mm", mm(w))
    } else {
        format!("a board of {} x {} mm", mm(w), mm(h))
    }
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
/// Files a design is made of. They are part of a project whatever their size.
fn design(name: &str) -> bool {
    let ext = name.rsplit_once('.').map_or("", |(_, e)| e);
    ext.starts_with("kicad_")
        || matches!(
            ext.to_ascii_lowercase().as_str(),
            "pretty"
                | "3dshapes"
                | "step"
                | "stp"
                | "stpz"
                | "wrl"
                | "wrz"
                | "lib"
                | "dcm"
                | "ttf"
                | "otf"
        )
        || matches!(name, "sym-lib-table" | "fp-lib-table")
}
/// Other files above this size are left out of revisions, checks and copies.
const UNRELATED: u64 = 8 << 20;
/// Digests of files that have not changed since they were last read.
fn known_digest(path: &Path, meta: &fs::Metadata, new: Option<String>) -> Option<String> {
    type Known = std::collections::HashMap<PathBuf, (u64, std::time::SystemTime, String)>;
    static KNOWN: std::sync::Mutex<Option<Known>> = std::sync::Mutex::new(None);
    let changed = meta.modified().ok()?;
    // Small files are read quickly. A file written just now can change again
    // without a new time stamp.
    if meta.len() < 64 << 10 || changed.elapsed().ok()? < Duration::from_secs(3) {
        return None;
    }
    let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    let known = known.get_or_insert_with(Known::new);
    if let Some(digest) = new {
        if known.len() > 4096 {
            known.clear();
        }
        known.insert(path.to_owned(), (meta.len(), changed, digest));
        return None;
    }
    let (len, time, digest) = known.get(path)?;
    (*len == meta.len() && *time == changed).then(|| digest.clone())
}
/// Digest of the files the editor shows. Libraries and other files can change
/// without touching what the user sees or edits.
fn design_digest(root: &Path) -> Result<String> {
    let mut files = vec![];
    for e in fs::read_dir(root)? {
        let e = e?;
        let name = e.file_name().to_string_lossy().into_owned();
        let shown = ["kicad_pcb", "kicad_sch", "kicad_pro", "kicad_dru"]
            .iter()
            .any(|x| name.ends_with(&format!(".{x}")));
        if shown && e.file_type()?.is_file() {
            files.push((name, hash(fs::read(e.path())?)));
        }
    }
    files.sort();
    Ok(hash(serde_json::to_vec(&files)?))
}
fn tree(p: &Path, to: Option<&Path>) -> Result<String> {
    walk(p, to, &mut vec![])
}
/// Digest of a project folder, copied to `to` when given. `skipped` lists links
/// and large unrelated files, which are never followed, read or copied.
fn walk(p: &Path, to: Option<&Path>, skipped: &mut Vec<Value>) -> Result<String> {
    let mut entries = fs::read_dir(p)?.collect::<std::io::Result<Vec<_>>>()?;
    entries.sort_by_key(|e| e.file_name());
    let mut manifest = vec![];
    for e in entries {
        let path = e.path();
        let name = e
            .file_name()
            .into_string()
            .map_err(|_| anyhow::anyhow!("invalid filename"))?;
        if ignored(&name) {
            continue;
        }
        let kind = e.file_type()?;
        if !(kind.is_file() || kind.is_dir()) {
            ensure!(
                !design(&name),
                "{name} is a link. Keep design files and libraries in the project folder itself"
            );
            skipped.push(json!({"name":name,"why":"link to another folder"}));
            continue;
        }
        let meta = e.metadata()?;
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            ensure!(
                meta.file_attributes() & 1024 == 0,
                "reparse point unsupported: {name}"
            );
        }
        if kind.is_file() && meta.len() > UNRELATED && !design(&name) {
            skipped.push(json!({"name":name,"why":"large file that is not part of the design"}));
            continue;
        }
        let dest = to.map(|t| t.join(&name));
        let digest = if kind.is_dir() {
            if let Some(d) = &dest {
                fs::create_dir(d)?;
            }
            walk(&path, dest.as_deref(), skipped)?
        } else if let Some(d) = dest {
            let bytes = fs::read(&path)?;
            fs::File::create_new(d)?.write_all(&bytes)?;
            hash(bytes)
        } else if let Some(digest) = known_digest(&path, &meta, None) {
            digest
        } else {
            let digest = hash(fs::read(&path)?);
            known_digest(&path, &meta, Some(digest.clone()));
            digest
        };
        manifest.push((name, kind.is_dir(), digest));
    }
    Ok(hash(serde_json::to_vec(&manifest)?))
}
/// A footprint from the project's own libraries or the installed ones.
fn footprint(project: &Path, id: &str) -> Result<String> {
    let (group, name) = id.split_once(':').context("invalid package ID")?;
    ensure!(
        [group, name].iter().all(|s| !s.is_empty()
            && !s.contains(['/', '\\', ':', '"'])
            && !s.chars().any(char::is_control)
            && !matches!(*s, "." | "..")),
        "invalid package ID"
    );
    if let Some(folder) = catalog::project_libraries(project, false)?.get(group) {
        return fs::read_to_string(folder.join(format!("{name}.kicad_mod")))
            .with_context(|| format!("Missing {id} in the project's footprint library {group}"));
    }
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
            let library = format!("{group}.pretty");
            if roots.iter().any(|r| r.join(&library).is_dir()) {
                format!("Missing {id}. KiCad's library {group} has no footprint {name}")
            } else {
                format!("Missing {id}. Install KiCad 10 footprints or set KICAD10_FOOTPRINT_DIR")
            }
        })?;
    fs::read_to_string(path).context("cannot read KiCad footprint")
}
/// Every sheet the root sheet uses, with its place in the hierarchy. Only files
/// inside the project folder are read.
fn sheets(root: &Path) -> Result<Vec<board::Sheet>> {
    let folder = root.parent().context("project folder")?;
    let mut found = vec![];
    let mut queue = vec![(String::new(), root.to_owned())];
    while let Some((path, file)) = queue.pop() {
        ensure!(found.len() < 64, "too many schematic sheets");
        let text = fs::read_to_string(&file)
            .with_context(|| format!("cannot read sheet {}", file.display()))?;
        for note in board::schematic::scene(&text)?["annotations"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|n| n["kind"] == "sheet")
        {
            let name = Path::new(note["file"].as_str().context("sheet file")?);
            ensure!(
                name.components()
                    .all(|c| matches!(c, std::path::Component::Normal(_))),
                "sheet {} is outside the project folder",
                name.display()
            );
            let id = note["id"].as_str().context("sheet id")?;
            queue.push((format!("{path}/{id}"), folder.join(name)));
        }
        found.push(board::Sheet { path, text });
    }
    Ok(found)
}
/// Pins whose electrical type was changed in the sheets, compared with the
/// libraries as they are now. Libraries that are not installed are left out.
fn pin_changes(project: &Path, root: &Path) -> Result<Vec<Value>> {
    let mut texts: Vec<String> = sheets(root)?.into_iter().map(|s| s.text).collect();
    texts.sort();
    texts.dedup(); // A sheet that is used twice.
    let mut ids = std::collections::BTreeSet::new();
    for text in &texts {
        ids.extend(board::schematic::placed_symbols(text)?);
    }
    let mut defs: std::collections::BTreeMap<String, Value> = board::schematic::library()?
        .into_iter()
        .filter_map(|d| Some((d["lib"].as_str()?.to_owned(), d)))
        .collect();
    let mut groups = std::collections::BTreeMap::<&str, Vec<&str>>::new();
    for id in &ids {
        if let Some((group, _)) = id.split_once(':') {
            groups.entry(group).or_default().push(id);
        }
    }
    for ids in groups.into_values() {
        for (id, text) in catalog::definitions(project, ids.into_iter()).unwrap_or_default() {
            defs.insert(id, board::catalog::detail(&text)?);
        }
    }
    let mut out = vec![];
    for text in &texts {
        out.extend(board::schematic::changed_types(text, |lib| {
            defs.get(lib).cloned()
        })?);
    }
    Ok(out)
}
/// Every part needs its own reference across all sheets. Only units of one
/// part share one.
fn unique_references(root: &Path, new: &std::collections::HashSet<&str>) -> Result<()> {
    let mut seen = std::collections::HashMap::new();
    for (index, sheet) in sheets(root)?.iter().enumerate() {
        let scene = board::schematic::scene(&sheet.text)?;
        for s in scene["symbols"].as_array().into_iter().flatten() {
            let reference = s["ref"].as_str().unwrap_or_default().to_owned();
            if !new.contains(reference.as_str()) {
                continue;
            }
            if let Some((other, lib, unit)) = seen.insert(
                reference.clone(),
                (index, s["lib"].clone(), s["unit"].clone()),
            ) {
                ensure!(
                    other == index || lib == s["lib"] && unit != s["unit"],
                    "duplicate reference {reference}: another sheet of this project already uses it"
                );
            }
        }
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
/// The nets and parts of a schematic as KiCad resolves them.
fn netlist(dir: &Path, sch: &Path) -> Result<board::Netlist> {
    let out = dir.join("facts.net");
    kicad(
        sch,
        &out,
        &["sch", "export", "netlist", "--format", "kicadsexpr"],
    )?;
    board::resolved(&fs::read_to_string(out)?)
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
        let mut skipped = vec![];
        let rev = walk(&self.root, None, &mut skipped)?;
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
        if !skipped.is_empty() {
            v["skipped"] = json!(skipped);
        }
        v["rules"] = json!({"fab_profile":self.settings()?["circuitforge_fab_profile"],"custom":fs::read_to_string(p.with_extension("kicad_dru")).ok(),"design":self.settings()?["board"]["design_settings"]["rules"],"net_settings":self.settings()?["net_settings"]});
        ensure!(tree(&self.root, None)? == rev, CHANGED);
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
        // Two boards, two KiCad processes. The report of a board that was already
        // checked, such as the last saved draft, is reused.
        let run = |dir: &Path, report: &str| {
            kicad::check_stored(
                &self.store,
                &dir.join(&self.name),
                &folder.join(report),
                parity,
            )
        };
        let (a, b) = std::thread::scope(|s| {
            let before = s.spawn(|| run(&base, "before.json"));
            let after = run(&folder.join("candidate"), "after.json");
            (before.join(), after)
        });
        let a = a.map_err(|_| anyhow::anyhow!("board check stopped"))??;
        let b = b?;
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
    /// Projects opened from the command line share the store of their parent
    /// folder, so each one has its own lock there.
    fn lock_name(&self) -> String {
        if self.is_live() {
            return "lock".into();
        }
        let key = hash(format!("{}\n{}", self.root.display(), self.name));
        format!("lock-{}", &key[..24])
    }
    fn lock(&self) -> Result<fs::File> {
        fs::create_dir_all(&self.store)?;
        ensure!(self.store.canonicalize()? == self.store, "invalid store");
        let file = fs::File::options()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(self.store.join(self.lock_name()))?;
        file.try_lock().context(
            "project busy: another check or save of this project is still running. Try again when it ends",
        )?;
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
        ensure!(tree(&self.root, None)? == rev, CHANGED);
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
            "design": design_digest(&self.root)?,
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
        // Another file in the folder, such as a new library, does not matter here.
        v["stale"] = json!(
            v["revision"] != current.as_str() && v["design"] != design_digest(&self.root)?.as_str()
        );
        v["found"] = json!(true);
        Ok(v)
    }
    pub fn discard_draft(&self) -> Result<Value> {
        match fs::remove_file(self.draft_file()) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(json!({"discarded": true})),
        }
    }
    /// Pins of the saved schematic whose type differs from the library.
    pub fn pin_changes(&self) -> Result<Vec<Value>> {
        pin_changes(&self.root, &self.path().with_extension("kicad_sch"))
    }
    /// Footprints with absolute pad centres, tracks and vias.
    /// Part groups, noise warnings and better places for the saved board.
    pub fn placement(&self) -> Result<Value> {
        let rev = tree(&self.root, None)?;
        let mut v = board::placement_advice(&fs::read_to_string(self.path())?)?;
        ensure!(tree(&self.root, None)? == rev, CHANGED);
        v["revision"] = json!(rev);
        Ok(v)
    }
    pub fn board(&self) -> Result<Value> {
        let rev = tree(&self.root, None)?;
        let mut v = board::pads(&fs::read_to_string(self.root.join(&self.name))?)?;
        ensure!(tree(&self.root, None)? == rev, CHANGED);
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
    /// What is on disk now, to notice files changed by an agent, KiCad or the user.
    pub fn state(&self) -> Result<Value> {
        Ok(json!({"revision":tree(&self.root, None)?,"design":design_digest(&self.root)?}))
    }
    pub fn scene(&self) -> Result<Value> {
        let design = design_digest(&self.root)?;
        let mut model = self.inspect()?;
        model["design"] = json!(design);
        model["saved_state"] = self.saved_state();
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
        ensure!(tree(&self.root, None)? == model["revision"], CHANGED);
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
            CHANGED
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
                    && supported(&report["kicad_version"])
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
            CHANGED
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
            CHANGED
        );
        let report = kicad::check_stored(
            &self.store,
            &base.join(&self.name),
            &temp.path().join("before.json"),
            false,
        )?;
        ensure!(
            tree(&base, None)? == revision && tree(&self.root, None)? == revision,
            CHANGED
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
        let settings: Value = serde_json::from_slice(&fs::read(file.with_extension("kicad_pro"))?)?;
        quality::review(
            &text,
            &mut validation,
            None,
            &report,
            &settings,
            &model,
            zones,
        )?;
        let loads = self.loads();
        quality::review_loads(&text, &mut validation, &loads)?;
        quality::review_widths(&text, &mut validation, &loads)?;
        quality::review_ipc(&text, &mut validation, &loads, &settings)?;
        ensure!(tree(&self.root, None)? == revision, CHANGED);
        Ok(json!({"revision":revision,"validation":validation}))
    }
    /// The stated datasheet facts against a schematic.
    fn datasheets(&self, dir: &Path, sch: &Path, loads: &board::Loads) -> Result<Value> {
        let list = netlist(dir, sch)?;
        Ok(board::datasheet_review(&list, &self.facts(), loads))
    }
    fn populate(
        &self,
        base: &Path,
        placements: &[board::Placement],
        options: &board::LayoutOptions,
    ) -> Result<board::Populated> {
        let board_path = base.join(&self.name);
        let file = board_path.with_extension("kicad_sch");
        let out = base.parent().unwrap().join("layout.net");
        kicad(
            &file,
            &out,
            &["sch", "export", "netlist", "--format", "kicadsexpr"],
        )?;
        board::populate_design(
            &fs::read_to_string(board_path)?,
            &sheets(&file)?,
            &fs::read_to_string(out)?,
            placements,
            options,
            |id| footprint(base, id),
            layout_id,
        )
    }
    /// `new` adds currents to the stated loads, which size the power tracks.
    pub fn layout(
        &self,
        rev: &str,
        placements: &[board::Placement],
        new: &board::Loads,
        options: &board::LayoutOptions,
    ) -> Result<Value> {
        let _guard = self.lock()?;
        let t = tempfile::tempdir_in(&self.store)?;
        let base = t.path().join("base");
        fs::create_dir(&base)?;
        ensure!(tree(&self.root, Some(&base))? == rev, CHANGED);
        let saved = fs::read_to_string(base.join(&self.name))?;
        let blank = board::is_template(&saved)?;
        if !blank && let (Some(area), Some((round, size))) = (options.area, board::shape(&saved)?) {
            ensure!(
                options.round == round && area == size,
                "the saved outline is {}, and this asks for {}. Leave out board to place the parts on the saved outline. To change it, ask the user first, then send cf_draft with that board and accept:[\"{OUTLINE_CHANGED}\"]",
                outline_name(round, size),
                outline_name(options.round, area)
            );
        }
        let board::Populated {
            text,
            edges,
            placements: spread,
            not_placed,
            changes,
        } = self.populate(&base, placements, options)?;
        ensure!(
            tree(&base, None)? == rev && tree(&self.root, None)? == rev,
            CHANGED
        );
        let fitted = if blank {
            let side = |i: usize| options.area.filter(|_| !options.round).map(|a| a[i]);
            let size = board::BoardSize {
                width_nm: side(0),
                height_nm: side(1),
                diameter_nm: options.area.filter(|_| options.round).map(|a| a[0]),
                ..Default::default()
            };
            board::resize(&text, &size, &edges, uuid)?
        } else {
            text.clone()
        };
        let mut data = board::inspect(&fitted)?;
        data["scene"] = board::scene(&fitted)?;
        data["pads"] = board::pads(&text)?;
        data["edges"] = json!(edges);
        if let Some(changes) = changes {
            data["pcb_diff"] = changes;
        }
        if !not_placed.is_empty() {
            data["not_placed"] = json!(not_placed);
        }
        if let Some(poses) = spread {
            data["placements"] = json!(poses);
        }
        data["power_nets"] = board::track_widths(&text, &self.state_loads(&text, new)?)?;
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
            not_placed: Default::default(),
            accept: vec![],
            revision,
            moves,
            routes: vec![],
            copper: board::CopperEdit::default(),
            sheets: vec![],
            zones: vec![],
            straighten: Some(false),
            layout_again: false,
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
            not_placed,
            accept,
            revision,
            moves,
            mut routes,
            copper: copper_edit,
            mut sheets,
            mut zones,
            straighten,
            layout_again,
        } = d;
        ensure!(
            placements.is_empty() || layout.is_some(),
            "placements require layout"
        );
        let placements = placements.as_slice();
        if let Some(other) = accept.iter().find(|a| !ACCEPT.contains(&a.as_str())) {
            anyhow::bail!(
                "accept has an unknown entry {other}. Use {}",
                ACCEPT.join(" or ")
            );
        }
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
            autoroute.is_none() || (!sync_pcb && sheets.is_empty()),
            "autoroute requires a separate PCB draft: leave out sheets and sync_pcb"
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
            + usize::from(straighten == Some(true))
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
                        + s.pin_types.len()
                        + s.rails.len()
                        + s.groups.len()
                        + usize::from(s.arrange.is_some())
                })
                .sum::<usize>();
        ensure!((1..=1024).contains(&count), "empty or oversized draft");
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
        ensure!(tree(&self.root, Some(&base))? == revision, CHANGED);
        ensure!(tree(&base, Some(&candidate))? == revision, CHANGED);
        let p = candidate.join(&self.name);
        let saved = fs::read_to_string(&p)?;
        // A board without parts has nothing to bring up to date. The sheet edit
        // is still good work.
        let nothing_to_sync = sync_pcb && !board::has_parts(&saved)?;
        ensure!(
            !nothing_to_sync || !sheets.is_empty(),
            "this board has no parts yet. Use cf_layout to place them"
        );
        let sync_pcb = sync_pcb && !nothing_to_sync;
        let mut edges = vec![];
        let mut left_out = vec![];
        let mut diff = Value::Null;
        // The blank template's outline is fitted to the parts. A board with an
        // outline of its own keeps it.
        let mut fit = board.is_some();
        let src = if let Some(digest) = &layout {
            ensure!(
                sheets.is_empty(),
                "Save the schematic change first, then place the parts in a second draft"
            );
            fit |= board::is_template(&saved)?;
            let size = board.as_ref().and_then(board::BoardSize::area);
            let options = board::LayoutOptions {
                area: size,
                round: board.as_ref().is_some_and(|b| b.diameter_nm.is_some()),
                not_placed,
                ..Default::default()
            };
            let made = self.populate(&base, placements, &options)?;
            let text = made.text;
            edges = made.edges;
            left_out = made.not_placed;
            diff = made.changes.unwrap_or_default();
            ensure!(
                layout_again || hash(&text) == *digest,
                "starter layout changed: it differs from the cf_layout call with this digest. Send the same placements and not_placed list, or run cf_layout again and use its digest"
            );
            text
        } else {
            saved.clone()
        };
        let placed_by_cf = layout.is_some() || sync_pcb || board::has_layout_ids(&src, layout_id)?;
        let profile = fab_profile.as_deref().map(quality::profile).transpose()?;
        let mut settings = quality::configure(
            &p.with_extension("kicad_pro"),
            profile.as_ref(),
            placed_by_cf,
        )?;
        let src = if let Some(profile) = &profile {
            ensure!(
                !sync_pcb,
                "apply fabrication profiles separately from PCB sync"
            );
            ensure!(
                autoroute
                    .as_ref()
                    .and_then(|a| a.copper_layers)
                    .is_none_or(|n| n == profile.copper_layers),
                "autoroute layer count conflicts with fabrication profile"
            );
            board::router::expand_stack(&src, profile.copper_layers)?
        } else {
            src
        };
        let mut src = board::edit_copper(&src, &copper_edit, uuid)?;
        // One part after the other, so tracks between two moved parts follow both.
        for m in &moves {
            ensure!(m.turns < 4, "turns must be 0 to 3");
            let xy = [m.x_nm, m.y_nm];
            if m.flip {
                // Pads change side, so the old tracks cannot follow them.
                src = board::flip(&src, &[&m.id])?;
            } else if m.tracks == Tracks::Follow {
                let carried = board::carry(&src, &m.id, xy, m.turns)?;
                src = board::edit_copper(&src, &carried, uuid)?;
            }
            let turns = if m.flip { (m.turns + 2) % 4 } else { m.turns };
            src = board::edit_pcb(&src, &[(&m.id, xy, turns)], &[], &[], uuid)?;
        }
        let mut routing = Value::Null;
        let mut routed_vias = vec![];
        let mut placed = src;
        if fit {
            placed = board::resize(
                &placed,
                board.as_ref().unwrap_or(&board::BoardSize::default()),
                &edges,
                uuid,
            )?;
            placed = board::centre_board(&saved, &placed)?;
        }
        // The outline somebody asked for stays until the user agrees to another one.
        // A circle is never fitted to the parts, so it was always asked for.
        let mut ask_user = vec![];
        if let Some(size) = &board {
            let was = if board::is_template(&saved)? {
                None
            } else {
                board::shape(&saved)?
            };
            let now = board::shape(&placed)?;
            let kept = !settings[OUTLINE].is_null() || was.is_some_and(|(round, _)| round);
            if let (Some(was), Some(now)) = (was, now)
                && kept
                && was != now
                && !accept.iter().any(|a| a == OUTLINE_CHANGED)
            {
                ask_user.push(json!({
                    "type":OUTLINE_CHANGED,"severity":"error","items":[],
                    "description":format!(
                        "The board outline was set to {}. This draft changes it to {}. Ask the user before changing it",
                        outline_name(was.0, was.1),
                        outline_name(now.0, now.1)
                    )
                }));
            }
            if let (Some((round, [w, h])), true) = (now, size.area().is_some()) {
                settings[OUTLINE] = if round {
                    json!({"diameter_nm":w})
                } else {
                    json!({"width_nm":w,"height_nm":h})
                };
                fs::write(
                    p.with_extension("kicad_pro"),
                    serde_json::to_vec_pretty(&settings)?,
                )?;
            }
        }
        // Text that a part, a pad or other text would cover moves to a free place.
        let mut silk = Value::Null;
        if placed_by_cf && (layout.is_some() || !moves.is_empty() || fit) {
            (placed, silk) = board::tidy_references(&placed, None)?;
        }
        let inset = (settings["board"]["design_settings"]["rules"]["min_copper_edge_clearance"]
            .as_f64()
            .unwrap_or(0.5)
            * 1e6)
            .ceil() as i64;
        board::default_zones(&placed, &mut zones, inset)?;
        let gaps = quality::gaps(&settings, p.with_extension("kicad_dru").is_file());
        // Steps are made plain before the router works around the drawn tracks.
        let mut straightened = Value::Null;
        let mut plain = |text: String| -> Result<String> {
            if straighten.is_some() || routes.is_empty() && copper_edit.tracks.is_empty() {
                return Ok(text);
            }
            let old = board::track_ids(&saved)?;
            let mut new = board::track_ids(&text)?;
            new.retain(|id| !old.contains(id));
            let (text, report) = board::straighten(&text, Some(&new), gaps)?;
            straightened = report;
            Ok(text)
        };
        let drawn = if routes.is_empty() {
            placed
        } else {
            board::edit_pcb(&placed, &[], &routes, &[], uuid)?
        };
        let placed = plain(drawn)?;
        let updated = if let Some(options) = &autoroute {
            let placed = if let Some(count) = options.copper_layers {
                board::router::expand_stack(&placed, count)?
            } else {
                placed
            };
            // Drawn tracks come first. The router works around them.
            let (placed, copper, report) = autoroute::run(&placed, &settings, options, uuid)?;
            let with_vias = copper.with_vias(&placed, uuid)?;
            routes = copper.routes;
            routed_vias = copper.vias;
            zones.extend(copper.zones);
            routing = report;
            board::edit_pcb(&with_vias, &[], &routes, &zones, uuid)?
        } else if zones.is_empty() {
            placed
        } else {
            board::edit_pcb(&placed, &[], &[], &zones, uuid)?
        };
        let updated = if straighten == Some(true) {
            let (text, report) = board::straighten(&updated, None, gaps)?;
            ensure!(
                !report.is_null() || count > 1,
                "There are no stepped tracks that can be made plain"
            );
            straightened = report;
            text
        } else {
            updated
        };
        let model = board::inspect(&updated)?;
        let layers = |m: &Value| {
            m["layers"].as_array().map_or(0, |l| {
                l.iter()
                    .filter(|l| l.as_str().is_some_and(|l| l.ends_with(".Cu")))
                    .count()
            })
        };
        let (was, now) = (layers(&board::inspect(&saved)?), layers(&model));
        if now > was && !accept.iter().any(|a| a == LAYERS_ADDED) {
            ask_user.push(json!({
                "type":LAYERS_ADDED,"severity":"error","items":[],
                "description":format!("The board has {was} copper layers. This draft makes it {now}, which costs more. Ask the user before adding layers")
            }));
        }
        ensure!(
            moves.iter().all(|m| model["footprints"]
                .as_array()
                .unwrap()
                .iter()
                .any(|x| x["id"] == m.id && x["xy_nm"] == json!([m.x_nm, m.y_nm]))),
            "pose verification failed"
        );
        fs::write(&p, &updated)?;
        let sch = Path::new(&self.name).with_extension("kicad_sch");
        let mut changed = std::collections::HashSet::new();
        let mut crowded = vec![];
        let mut crowded_text = vec![];
        let mut repeated = vec![];
        let mut grouping = vec![];
        let mut pages = vec![];
        let hierarchy = if sheets.is_empty() {
            (String::new(), json!([]))
        } else {
            let v = board::schematic::scene(&fs::read_to_string(candidate.join(&sch))?)?;
            (
                v["id"].as_str().unwrap_or_default().to_owned(),
                v["annotations"].clone(),
            )
        };
        // Where new symbols of a sheet belong: the root, or a child used once.
        let instance = |file: &str| -> Option<String> {
            if Path::new(file) == sch {
                return Some(format!("/{}", hierarchy.0));
            }
            let mut uses = hierarchy.1.as_array()?.iter().filter(|a| a["file"] == file);
            let id = uses.next()?["id"].as_str()?;
            uses.next()
                .is_none()
                .then(|| format!("/{}/{id}", hierarchy.0))
        };
        for op in &mut sheets {
            ensure!(
                changed.insert(op.file.clone())
                    && fs::read_dir(&base)?
                        .flatten()
                        .any(|e| e.file_name().to_str() == Some(&op.file)
                            && e.path().extension().is_some_and(|x| x == "kicad_sch")
                            && e.path().is_file()),
                "unknown or duplicate sheet"
            );
            let path = candidate.join(&op.file);
            let text = fs::read_to_string(&path)?;
            let mut external = catalog::definitions(
                &candidate,
                op.symbols
                    .iter()
                    .filter(|a| a.id.is_none())
                    .map(|a| a.lib.as_str())
                    .chain(op.rails.iter().filter_map(|r| r.power.as_deref())),
            )?;
            // A sheet that was still empty may move as a whole.
            let was = board::schematic::scene(&text)?;
            let fresh = ["symbols", "wires", "annotations"]
                .iter()
                .all(|k| was[*k].as_array().is_none_or(Vec::is_empty));
            let wrong = board::schematic::part_mistakes(
                &text,
                op,
                &external,
                |id| footprint(&candidate, id),
                |def, asked| catalog::fitting(&candidate, def, asked),
            )?;
            ensure!(
                wrong.len() < 2,
                "{} mistakes in the parts. Correct all of them in one draft:\n{}",
                wrong.len(),
                wrong.join("\n")
            );
            ensure!(wrong.is_empty(), "{}", wrong[0]);
            let asked = op.arrange;
            if asked.is_none() && fresh && board::schematic::all_in_blocks(op) {
                op.arrange = Some(true);
            }
            if op.arrange == Some(true) && fresh {
                external.extend(catalog::supplies(
                    &candidate,
                    op.labels.iter().map(|l| l.text.trim()),
                ));
            }
            let draw = |op: &board::schematic::SheetEdit| {
                board::schematic::edit_with(
                    &text,
                    op,
                    sch.file_stem()
                        .and_then(|s| s.to_str())
                        .context("project name")?,
                    instance(&op.file).as_deref(),
                    &mut uuid,
                    &external,
                    |id| footprint(&candidate, id),
                )
            };
            let mut edited = draw(op);
            let mut kept_places = None;
            if edited.is_err() && asked.is_none() && op.arrange == Some(true) {
                // Drawn as it was sent, when it cannot be arranged. An error in the
                // parts themselves comes up again here.
                op.arrange = None;
                kept_places = edited.err().map(|e| format!("{e:#}"));
                edited = draw(op);
            }
            let edited = edited?;
            let arranged = op.arrange == Some(true);
            if arranged {
                let now = board::schematic::scene(&edited)?;
                pages.push(json!({"file":op.file,"arranged":true,"paper_mm":now["paper"],"message":"The blocks and their parts were lined up. Connections are as you sent them. Read cf_inspect sheet for the new positions before you add to it"}));
            } else if let Some(why) = kept_places {
                pages.push(json!({"file":op.file,"arranged":false,"message":format!("The blocks were not lined up: {why}")}));
            }
            op.arrange = asked;
            let new: std::collections::HashSet<String> =
                op.symbols.iter().map(|s| s.reference.clone()).collect();
            crowded.extend(board::schematic::crowded(&edited, &new)?);
            crowded_text.extend(board::schematic::crowded_text(&edited, &new)?);
            // Arranging already joined the rows that belong together.
            repeated.extend(
                board::schematic::repeated_power(&edited)?
                    .into_iter()
                    .filter(|_| !arranged)
                    .map(|mut f| {
                        f["file"] = json!(op.file);
                        f
                    }),
            );
            let mut groups = board::schematic::grouping(&edited)?;
            groups["file"] = json!(op.file);
            grouping.push(groups);
            let (edited, mut report) = if arranged {
                (edited, Value::Null)
            } else {
                board::keep_on_sheet(&edited, fresh)?
            };
            if report.is_object() {
                report["file"] = json!(op.file);
                pages.push(report);
            }
            fs::write(path, edited)?;
        }
        let new: std::collections::HashSet<&str> = sheets
            .iter()
            .flat_map(|op| &op.symbols)
            .filter(|s| s.id.is_none() && !s.reference.starts_with('#'))
            .map(|s| s.reference.as_str())
            .collect();
        if !new.is_empty() {
            unique_references(&candidate.join(&sch), &new)?;
        }
        if sync_pcb {
            let options = board::LayoutOptions {
                remove: sheets
                    .iter()
                    .flat_map(|s| s.remove.iter().cloned())
                    .collect(),
                ..Default::default()
            };
            let made = self.populate(&candidate, &[], &options)?;
            diff = made.changes.unwrap_or_default();
            left_out = made.not_placed;
            let (text, moved) = board::tidy_references(&made.text, None)?;
            silk = moved;
            fs::write(&p, text)?;
        }
        let copper = board.is_some()
            || fab_profile.is_some()
            || autoroute.is_some()
            || straighten == Some(true)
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
        // A new placement can be saved first and routed afterwards.
        // Beside saved parts only the connections of the new ones may be open.
        if layout.is_some() && diff.is_null() && autoroute.is_none() {
            policy::allow_unrouted(&mut check);
        } else if !diff.is_null() && autoroute.is_none() {
            let added: Vec<&str> = diff
                .as_array()
                .into_iter()
                .flatten()
                .filter(|d| d["action"] == "add")
                .filter_map(|d| d["reference"].as_str())
                .collect();
            policy::allow_new_parts(&mut check, &added);
        }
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
        // Errors never keep work from being saved. Only the user can give up an
        // outline they asked for.
        let can_save = ask_user.is_empty();
        if !can_save {
            check["allowed"] = json!(false);
            if let Some(list) = check["blocking_findings"].as_array_mut() {
                list.append(&mut ask_user);
            }
        }
        let loads = self.loads();
        if !loads.is_empty() {
            quality::review_loads(&checked_text, &mut check, &loads)?;
        }
        if copper {
            quality::review_ipc(&checked_text, &mut check, &loads, &settings)?;
        }
        if !silk.is_null() {
            check["silk_text"] = silk;
        }
        if !routes.is_empty() || !copper_edit.is_empty() {
            quality::review_widths(&checked_text, &mut check, &loads)?;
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
        if !diff.is_null() {
            check["pcb_diff"] = diff;
        }
        if !left_out.is_empty() {
            check["not_placed"] = json!(left_out);
        }

        if !straightened.is_null() {
            check["straightened"] = straightened;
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
                for (via, side) in route.vias.iter().zip(route.layers().windows(2)) {
                    let (from, to) = (side[0], side[1]);
                    transitions.push(json!({"route":index,"net":route.net,"xy_nm":route.points[via.point],"from":from,"to":to,"size_nm":via.size_nm,"drill_nm":via.drill_nm}));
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
            if nothing_to_sync {
                check["pcb_sync"] = json!(
                    "This board has no parts yet, so only the schematic was changed. Commit it, then use cf_layout to place the parts"
                );
            }
            if !pages.is_empty() {
                check["sheets_fitted"] = json!(pages);
            }
            if !crowded.is_empty() {
                check["crowded_symbols"] = json!(crowded);
            }
            if !crowded_text.is_empty() {
                check["crowded_text"] = json!(crowded_text);
            }
            if !repeated.is_empty() {
                check["repeated_power"] = json!(repeated);
            }
            check["grouping"] = json!(grouping);
            if sheets.iter().any(|s| !s.pin_types.is_empty()) {
                check["pin_types"] = json!(pin_changes(&candidate, &candidate.join(&sch))?);
            }
            check["datasheets"] = self.datasheets(dir, &candidate.join(&sch), &loads)?;
        }
        check["can_save"] = json!(can_save);
        check["state"] = self.state_of(&check, &candidate)?;
        let id = moves.first().map(|x| &x.id);
        let xy = moves.first().map(|x| [x.x_nm, x.y_nm]);
        ensure!(
            tree(&base, None)? == revision
                && tree(&self.root, None)? == revision
                && tree(&candidate, None)? == digest,
            CHANGED
        );
        // Cancelled after the last KiCad run.
        ensure!(!board::router::stopped(), CANCELLED);
        let ticket = json!({"outline":board,"accept":accept,"not_placed":left_out,"fab_profile":fab_profile,"autoroute":autoroute,"routed_vias":routed_vias,"sync_pcb":sync_pcb,"layout":layout,"placements":placements,"moves":moves,"sheets":sheets,"routes":routes,"copper":copper_edit,"zones":zones,"straighten":straighten,"attempt":dir.file_name().unwrap().to_str(),"project":self.root,"board":self.name,"revision":revision,"digest":digest,"id":id,"xy_nm":xy,"validation":check});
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
    /// The errors and open connections that a saved draft leaves in the project.
    /// Without sheet edits no ERC ran, so its count comes from the last save.
    fn state_of(&self, check: &Value, candidate: &Path) -> Result<Value> {
        let judged = check["blocking_findings"].as_array().map_or(0, |l| {
            l.iter()
                .filter(|f| {
                    f["severity"] != "error"
                        && !f["type"].as_str().is_some_and(|t| ACCEPT.contains(&t))
                })
                .count()
        });
        let erc = match &check["erc"]["errors"] {
            Value::Null => self.saved_state()["erc_errors"].clone(),
            n => n.clone(),
        };
        Ok(json!({
            "drc_errors":check["errors"].as_u64().unwrap_or(0) + judged as u64,
            "erc_errors":erc,"unrouted":check["unrouted"],"design":design_digest(candidate)?
        }))
    }
    /// What the last checked save left open. Null when the design was changed since,
    /// or was never saved here.
    pub fn saved_state(&self) -> Value {
        let read = || -> Option<Value> {
            let head = fs::read_to_string(self.store.join("head")).ok()?;
            let known = head.len() == 64 && head.bytes().all(|b| b.is_ascii_hexdigit());
            let bytes =
                fs::read(self.store.join(known.then_some(&head)?).join("ticket.json")).ok()?;
            let ticket: Value = serde_json::from_slice(&bytes).ok()?;
            let state = ticket["validation"]["state"].clone();
            (hash(&bytes) == head && state["design"] == design_digest(&self.root).ok()?)
                .then_some(state)
        };
        read().unwrap_or(Value::Null)
    }
    /// What an earlier draft of this project asked for, to correct and send again.
    pub fn draft_input(&self, tx: &str) -> Result<Value> {
        ensure!(
            tx.len() == 64 && tx.bytes().all(|b| b.is_ascii_hexdigit()),
            "invalid transaction"
        );
        let bytes = fs::read(self.store.join(tx).join("ticket.json"))
            .context("unknown draft. It may belong to another project")?;
        ensure!(
            hash(&bytes) == tx,
            "The record of this draft was changed on disk. Run the checks again"
        );
        let mut t: Value = serde_json::from_slice(&bytes)?;
        ensure!(
            t["project"] == json!(self.root) && t["board"] == self.name,
            "This draft belongs to another project"
        );
        let mut out = json!({});
        for (from, to) in [
            ("revision", "revision"),
            ("outline", "board"),
            ("fab_profile", "fab_profile"),
            ("autoroute", "autoroute"),
            ("sync_pcb", "sync_pcb"),
            ("layout", "layout"),
            ("placements", "placements"),
            ("not_placed", "not_placed"),
            ("accept", "accept"),
            ("moves", "moves"),
            ("sheets", "sheets"),
            ("routes", "routes"),
            ("copper", "copper"),
            ("zones", "zones"),
            ("straighten", "straighten"),
        ] {
            let v = t[from].take();
            if !v.is_null() {
                out[to] = v;
            }
        }
        Ok(out)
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
        ensure!(
            hash(&bytes) == tx,
            "The record of this draft was changed on disk. Run the checks again"
        );
        let ticket: Value = serde_json::from_slice(&bytes)?;
        ensure!(
            ticket["project"] == json!(self.root) && ticket["board"] == self.name,
            "This draft belongs to another project"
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
                    "This draft is out of date. Run the checks again"
                );
            }
            return Ok(
                json!({"preview":ticket,"aborted":aborted.exists(),"export_exists":target.exists()}),
            );
        }
        if action == "abort" {
            ensure!(!target.exists(), "This draft is already saved");
            fs::write(aborted, b"aborted")?;
            return Ok(json!({"aborted":true}));
        }
        ensure!(action == "commit" || undo, "unknown action");
        ensure!(
            !aborted.exists() && ticket["digest"] == digest,
            "This draft was dropped or replaced. Run the checks again"
        );
        ensure!(savable(&ticket["validation"]), NOT_SAVED);
        let expected = if undo {
            &ticket["revision"]
        } else {
            &ticket["digest"]
        };
        let mark = dir.join(action);
        let receipt = json!({"parent":self.root,"transaction":tx,"digest":expected});
        if undo {
            ensure!(
                dir.join("commit").exists(),
                "This draft was never saved, so there is nothing to undo"
            )
        }
        if target.try_exists()? {
            ensure!(
                (mark.exists() || dir.join(format!("{action}.intent")).exists())
                    && tree(&target, None)? == *expected,
                "Another folder with the same name is in the way. Nothing was replaced"
            );
            if !mark.exists() {
                fs::write(mark, tx)?;
            }
            return Ok(json!({"output":target,"receipt":receipt,"replayed":true}));
        }
        ensure!(tree(&self.root, None)? == ticket["revision"], CHANGED);
        let temp = tempfile::tempdir_in(&self.store)?;
        let src = dir.join(if undo { "base" } else { "candidate" });
        ensure!(
            tree(&src, Some(temp.path()))? == *expected,
            "The checked draft was changed on disk. Run the checks again"
        );
        ensure!(
            tree(temp.path(), None)? == *expected && tree(&self.root, None)? == ticket["revision"],
            CHANGED
        );
        fs::write(dir.join(format!("{action}.intent")), tx)?;
        ensure!(
            !target.try_exists()?,
            "Another folder with the same name is in the way. Nothing was replaced"
        );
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
            "The saved files could not be confirmed. Close other programs that use this project and try again"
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
            let pcb = board::populate(
                blank,
                &sch,
                &netlist,
                &[],
                |id| footprint(Path::new("samples/Blank"), id),
                |_| uuid().unwrap(),
            )?;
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
            let v = check_board(&path, &t.path().join("check.json"), false)?;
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
                    |key| Ok(footprint(Path::new("samples/Blank"), key)?
                        .replace("(pad \"2\"", "(pad \"1\"")),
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
        // A file the editor does not show, such as a new library, does not matter.
        fs::write(root.join("notes.txt"), "changed")?;
        assert_ne!(tree(&p.root, None)?, rev);
        assert_eq!(p.load_draft()?["stale"], false);
        fs::write(root.join("Divider.kicad_dru"), "(version 1)")?;
        assert_eq!(p.load_draft()?["stale"], true);
        p.discard_draft()?;
        p.discard_draft()?;
        assert_eq!(p.load_draft()?["found"], false);
        Ok(())
    }
}
