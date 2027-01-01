use super::*;
use board::catalog::{Entry, detail, kind, project_table, resolve_many, scan};
use std::collections::BTreeMap;
use std::sync::Mutex;

fn directory(symbols: bool) -> PathBuf {
    let (var, folder) = if symbols {
        ("KICAD10_SYMBOL_DIR", "symbols")
    } else {
        ("KICAD10_FOOTPRINT_DIR", "footprints")
    };
    if let Some(path) = std::env::var_os(var) {
        return path.into();
    }
    let exe = cli();
    let mut roots = Vec::new();
    if let Some(prefix) = exe.parent().and_then(Path::parent) {
        roots.push(prefix.join("share/kicad").join(folder))
    }
    #[cfg(target_os = "linux")]
    for path in ["/usr/share/kicad", "/usr/local/share/kicad"] {
        roots.push(Path::new(path).join(folder))
    }
    roots
        .iter()
        .find(|p| p.is_dir())
        .cloned()
        .unwrap_or_else(|| roots.into_iter().next().unwrap_or_default())
}
pub(super) fn cache_path() -> Option<PathBuf> {
    let base = std::env::var_os("CIRCUITFORGE_CACHE_DIR")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os(if cfg!(windows) {
                "LOCALAPPDATA"
            } else {
                "XDG_CACHE_HOME"
            })
            .map(PathBuf::from)
        })
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))?;
    Some(base.join("CircuitForge/kicad-10.0/library-v2.json"))
}
fn files(root: &Path, ext: &str) -> Result<BTreeMap<String, PathBuf>> {
    let mut out = BTreeMap::new();
    for entry in
        fs::read_dir(root).with_context(|| format!("missing library folder {}", root.display()))?
    {
        let entry = entry?;
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) == Some(ext)
            && (if ext == "pretty" {
                entry.file_type()?.is_dir()
            } else {
                entry.file_type()?.is_file()
            })
        {
            let name = path
                .file_stem()
                .and_then(|s| s.to_str())
                .context("library name encoding")?;
            out.insert(name.to_owned(), path);
        }
    }
    Ok(out)
}
#[derive(Serialize, Deserialize, Default)]
struct Cache {
    stamp: String,
    symbols: Vec<Entry>,
    footprints: Vec<String>,
}
static INDEX: Mutex<Option<Cache>> = Mutex::new(None);
fn load(root: &Path, fp: &Path, path: Option<&Path>, slot: &mut Option<Cache>) -> Result<()> {
    let libs = files(root, "kicad_sym")?;
    ensure!(
        !libs.is_empty(),
        "no .kicad_sym files in {}",
        root.display()
    );
    let packages = if fp.is_dir() {
        files(fp, "pretty")?
    } else {
        BTreeMap::new()
    };
    let mut digest = Sha256::new();
    for file in libs.values().chain(packages.values()) {
        let m = file.metadata()?;
        digest.update(format!("{:?}:{}:{:?}", file, m.len(), m.modified()?));
    }
    let stamp = format!("{:x}", digest.finalize());
    if slot.as_ref().is_some_and(|c| c.stamp == stamp) {
        return Ok(());
    }
    if let Some(path) = path
        && let Ok(bytes) = fs::read(path)
        && let Ok(c) = serde_json::from_slice::<Cache>(&bytes)
        && c.stamp == stamp
    {
        *slot = Some(c);
        return Ok(());
    }
    let mut index = Cache {
        stamp,
        ..Default::default()
    };
    for (name, file) in libs {
        let src = fs::read_to_string(&file)?;
        index
            .symbols
            .extend(scan(&name, &src).with_context(|| format!("reading {}", file.display()))?);
    }
    for (library, folder) in packages {
        for name in files(&folder, "kicad_mod")?.keys() {
            index.footprints.push(format!("{library}:{name}"))
        }
    }
    if let Some(path) = path
        && let Some(parent) = path.parent()
        && fs::create_dir_all(parent).is_ok()
        && let Ok(mut tmp) = tempfile::NamedTempFile::new_in(parent)
        && serde_json::to_writer(&mut tmp, &index).is_ok()
    {
        let _ = tmp.persist(path);
    }
    *slot = Some(index);
    Ok(())
}
/// Libraries the project keeps in its own folder and names in its table. As in
/// KiCad they come before installed ones with the same name.
pub(super) fn project_libraries(
    project: &Path,
    symbols: bool,
) -> Result<BTreeMap<String, PathBuf>> {
    let table = project.join(if symbols {
        "sym-lib-table"
    } else {
        "fp-lib-table"
    });
    if !table.is_file() {
        return Ok(BTreeMap::new());
    }
    let list = project_table(&fs::read_to_string(&table)?)
        .with_context(|| format!("reading {}", table.display()))?;
    Ok(list
        .into_iter()
        .map(|(name, path)| (name, project.join(path)))
        .collect())
}
/// Definitions in the project's own symbol libraries. The built-in library is
/// listed separately. Unreadable libraries are reported, not hidden.
fn project_symbols(project: &Path) -> Result<(Vec<Value>, Vec<String>)> {
    let (mut defs, mut errors) = (vec![], vec![]);
    for (name, path) in project_libraries(project, true)? {
        if name == "CircuitForge" {
            continue;
        }
        let read = || -> Result<Vec<Value>> {
            let src = fs::read_to_string(&path)?;
            let ids: Vec<_> = scan(&name, &src)?.into_iter().map(|e| e.lib).collect();
            resolve_many(ids.iter().map(String::as_str), &src)?
                .values()
                .map(|text| detail(text))
                .collect()
        };
        match read() {
            Ok(list) => defs.extend(list),
            Err(e) => errors.push(format!("project symbol library {name}: {e:#}")),
        }
    }
    Ok((defs, errors))
}
/// Footprint names in the project's own libraries.
fn project_footprints(project: &Path) -> Result<(BTreeMap<String, PathBuf>, Vec<String>)> {
    let (mut names, mut errors) = (BTreeMap::new(), vec![]);
    for (group, folder) in project_libraries(project, false)? {
        match files(&folder, "kicad_mod") {
            Ok(list) => names.extend(
                list.into_iter()
                    .map(|(name, path)| (format!("{group}:{name}"), path)),
            ),
            Err(e) => errors.push(format!("project footprint library {group}: {e:#}")),
        }
    }
    Ok((names, errors))
}
/// Only paths enumerated from the project's tables or the installed directory
/// are ever read.
pub(super) fn definitions<'a>(
    project: &Path,
    ids: impl Iterator<Item = &'a str>,
) -> Result<BTreeMap<String, String>> {
    let mut out = BTreeMap::new();
    let mut groups = BTreeMap::<_, std::collections::BTreeSet<_>>::new();
    for id in ids.filter(|id| !id.starts_with("CircuitForge:")) {
        let (group, _) = id.split_once(':').context("expected library:symbol")?;
        groups.entry(group).or_default().insert(id);
    }
    if !groups.is_empty() {
        let own = project_libraries(project, true)?;
        let libs = if groups.keys().all(|g| own.contains_key(*g)) {
            BTreeMap::new()
        } else {
            files(&directory(true), "kicad_sym")?
        };
        for (group, ids) in groups {
            let path = own.get(group).or_else(|| libs.get(group)).with_context(|| {
                format!("missing symbol library {group}: it is not installed with KiCad. {ADD_LIBRARY}")
            })?;
            let src =
                fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
            out.extend(resolve_many(ids, &src).with_context(|| format!("symbol library {group}"))?);
        }
    }
    Ok(out)
}
/// KiCad's power symbols for those net names that have one, such as +3V3 or GND.
/// Up to three installed packages for a symbol, those most like `asked` first.
pub(super) fn fitting(project: &Path, def: &Value, asked: &str) -> Vec<String> {
    let mut all: Vec<String> =
        project_footprints(project).map_or(vec![], |p| p.0.into_keys().collect());
    for (group, folder) in files(&directory(false), "pretty").unwrap_or_default() {
        for name in files(&folder, "kicad_mod").unwrap_or_default().into_keys() {
            all.push(format!("{group}:{name}"));
        }
    }
    all.retain(|id| board::packages::candidate(def, id));
    let words = |id: &str| -> std::collections::BTreeSet<String> {
        id.split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|w| !w.is_empty())
            .map(str::to_ascii_lowercase)
            .collect()
    };
    let wanted = words(asked);
    all.sort_by_key(|id| {
        (
            std::cmp::Reverse(words(id).intersection(&wanted).count()),
            id.len(),
        )
    });
    all.into_iter()
        .filter(|id| {
            footprint(project, id).is_ok_and(|src| board::packages::verify(def, id, &src).is_ok())
        })
        .take(3)
        .collect()
}
pub(super) fn supplies<'a>(
    project: &Path,
    nets: impl Iterator<Item = &'a str>,
) -> BTreeMap<String, String> {
    nets.filter(|n| {
        n.starts_with(['+', '-'])
            || n.contains("GND")
            || ["VCC", "VDD", "VSS", "VEE", "VBUS", "VDDA", "VSSA", "Earth"].contains(n)
    })
    .collect::<std::collections::BTreeSet<_>>()
    .into_iter()
    .filter_map(|n| {
        let id = format!("power:{n}");
        definitions(project, std::iter::once(id.as_str())).ok()
    })
    .flatten()
    .collect()
}
const ADD_LIBRARY: &str = "For a part KiCad lacks, save a symbol made from its datasheet as NAME.kicad_sym in the project folder and add (lib (name \"NAME\")(type \"KiCad\")(uri \"${KIPRJMOD}/NAME.kicad_sym\")(options \"\")(descr \"\")) to sym-lib-table. Footprints go in NAME.pretty and fp-lib-table. Then use source project";
fn matches(query: &Value, e: &Entry) -> bool {
    if query["pin_count"]
        .as_u64()
        .is_some_and(|n| n != e.pin_count as u64)
        || query["kind"]
            .as_str()
            .is_some_and(|s| !s.is_empty() && s != e.kind)
    {
        return false;
    }
    if query["filter"].as_str().unwrap_or_default().is_empty() {
        return true;
    }
    let hay = format!(
        "{} {} {} {} {} {}",
        e.lib, e.description, e.keywords, e.kind, e.value, e.footprint
    )
    .to_lowercase();
    query["filter"]
        .as_str()
        .unwrap_or("")
        .split_whitespace()
        .all(|word| hay.contains(&word.to_lowercase()))
}
fn entry(d: &Value) -> Entry {
    let get = |key: &str| d[key].as_str().unwrap_or_default().to_string();
    let pins = d["pins"].as_array().unwrap();
    Entry {
        lib: get("lib"),
        description: get("description"),
        keywords: get("keywords"),
        footprint: get("footprint"),
        ki_fp_filters: get("ki_fp_filters"),
        prefix: get("prefix"),
        value: get("value"),
        kind: kind(&get("lib")).into(),
        units: pins
            .iter()
            .filter_map(|k| k["unit"].as_u64())
            .max()
            .unwrap_or(1)
            .max(1) as usize,
        pin_count: pins.len(),
        power: d["power"] == true,
    }
}
fn page<'a>(a: &Value, entries: impl Iterator<Item = &'a Entry>) -> Result<Value> {
    let offset = a["offset"].as_u64().unwrap_or(0) as usize;
    let mut hits = entries.filter(|e| matches(a, e)).collect::<Vec<_>>();
    let filter = a["filter"].as_str().unwrap_or("");
    hits.sort_by_key(|e| !e.lib.eq_ignore_ascii_case(filter));
    ensure!(offset <= hits.len(), "invalid offset");
    let end = (offset + 25).min(hits.len());
    Ok(
        json!({"symbols":hits[offset..end],"total":hits.len(),"next":(end<hits.len()).then_some(end)}),
    )
}
fn footprint_page<'a>(a: &Value, names: impl Iterator<Item = &'a String>) -> Result<Value> {
    let q = a["filter"].as_str().unwrap_or("").to_lowercase();
    let names = names
        .filter(|s| {
            s.to_lowercase().contains(&q) && a["symbol"].as_str().is_none_or(|id| id == s.as_str())
        })
        .collect::<Vec<_>>();
    let start = a["offset"].as_u64().unwrap_or(0) as usize;
    ensure!(start <= names.len(), "invalid offset");
    let end = names.len().min(start + 25);
    Ok(
        json!({"footprints":names[start..end],"total":names.len(),"next":(end<names.len()).then_some(end)}),
    )
}
impl Project {
    /// The project's own libraries first, since new parts are placed from them,
    /// then symbols that only exist inside its sheets.
    fn project_defs(&self) -> Result<(Vec<Value>, Vec<String>)> {
        let (mut defs, errors) = project_symbols(&self.root)?;
        for doc in self.scene()?["schematics"].as_array().unwrap() {
            defs.extend(doc["contents"]["defs"].as_array().unwrap().iter().cloned())
        }
        Ok((defs, errors))
    }
    pub fn catalog(&self, a: &Value, revision: &Value, workspace: bool) -> Result<Value> {
        if a.get("ids").is_some() || a.get("filters").is_some() {
            ensure!(
                ["ids", "filters", "symbol", "filter"]
                    .iter()
                    .filter(|k| a.get(**k).is_some())
                    .count()
                    == 1,
                "choose one of ids, filters, symbol or filter"
            );
            let (key, field) = if a.get("ids").is_some() {
                ("ids", "symbol")
            } else {
                ("filters", "filter")
            };
            let mut single = a.clone();
            let queries = single.as_object_mut().unwrap().remove(key).unwrap();
            let queries = queries.as_array().context("expected an array of strings")?;
            ensure!(
                (1..=32).contains(&queries.len()),
                "provide 1-32 library queries"
            );
            let mut results = vec![];
            for (i, q) in queries.iter().enumerate() {
                ensure!(
                    q.as_str().is_some_and(|s| !s.is_empty()),
                    "expected nonempty library names"
                );
                single[field] = q.clone();
                let mut page = self
                    .catalog_one(&single, revision, workspace, i == 0)
                    .unwrap_or_else(|e| json!({"error":e.to_string()}));
                page["query"] = q.clone();
                results.push(page);
            }
            return Ok(json!({"revision":revision,"results":results}));
        }
        self.catalog_one(a, revision, workspace, true)
    }
    fn catalog_one(
        &self,
        a: &Value,
        revision: &Value,
        workspace: bool,
        refresh: bool,
    ) -> Result<Value> {
        let compact = !workspace && a["full"] != true;
        let source = a["source"].as_str().unwrap_or("builtin");
        if a["item"] == "packages" {
            let id = a["symbol"]
                .as_str()
                .context("specify symbol as library:name")?;
            let def = if id.starts_with("CircuitForge:") {
                board::schematic::library()?
                    .into_iter()
                    .find(|d| d["lib"] == id)
                    .context("unknown built-in")?
            } else if source == "project"
                && let Some(def) = self.project_defs()?.0.into_iter().find(|d| d["lib"] == id)
            {
                def
            } else {
                let defs = definitions(&self.root, std::iter::once(id))?;
                detail(defs.get(id).context("missing installed symbol")?)?
            };
            let filter = a["filter"].as_str().unwrap_or("").to_ascii_lowercase();
            let mut packages = vec![];
            let mut skipped = 0;
            let own = project_libraries(&self.root, false)?;
            let mut groups = files(&directory(false), "pretty")?;
            groups.retain(|group, _| !own.contains_key(group));
            let mut modules = project_footprints(&self.root)?.0;
            for (group, folder) in groups {
                for (name, path) in files(&folder, "kicad_mod")? {
                    modules.insert(format!("{group}:{name}"), path);
                }
            }
            // The user may look beyond the symbol's own filters. All installed files
            // are too many to read, so that needs a search text.
            const MOST: usize = 400;
            let all = a["all"] == true;
            let mut read = 0;
            for (module, path) in modules {
                let usual = board::packages::candidate(&def, &module);
                let mine = workspace
                    && module
                        .split_once(':')
                        .is_some_and(|(g, _)| own.contains_key(g));
                if !module.to_ascii_lowercase().contains(&filter)
                    || !(usual || mine || all && filter.len() > 1 && read < MOST)
                {
                    continue;
                }
                read += usize::from(!usual && !mine);
                match fs::read_to_string(&path)
                    .map_err(anyhow::Error::from)
                    .and_then(|src| board::packages::verify_as(&def, &module, &src, true))
                {
                    Ok(info) => packages.push(info),
                    Err(_) => skipped += 1,
                }
            }
            packages.sort_by_key(|p| {
                let n = p["footprint"].as_str().unwrap();
                if p["outside_filters"] == true {
                    3
                } else if p["footprint"] == def["footprint"] {
                    0
                } else if n.ends_with("Metric") || n.ends_with("P2.54mm_Vertical") {
                    1
                } else {
                    2
                }
            });
            let start = a["offset"].as_u64().unwrap_or(0) as usize;
            ensure!(start <= packages.len(), "invalid offset");
            let end = if workspace {
                packages.len()
            } else {
                (start + 25).min(packages.len())
            };
            return Ok(
                json!({"revision":revision,"symbol":id,"packages":packages[start..end],"skipped":skipped,"total":packages.len(),"more":read>=MOST,"next":(end<packages.len()).then_some(end),"note":"Numbering verified only. Body is F.Fab extent. Pitch is minimum pad-center spacing. Check the manufacturer drawing."}),
            );
        }
        if a["item"] == "footprint" && source == "project" {
            let (names, errors) = project_footprints(&self.root)?;
            let mut v = footprint_page(a, names.keys())?;
            v["revision"] = revision.clone();
            if !errors.is_empty() {
                v["library_errors"] = json!(errors);
            }
            return Ok(v);
        }
        let mut errors = vec![];
        let mut defs = BTreeMap::new();
        let mut result = match source {
            "builtin" | "project" => {
                let mut entries = vec![];
                let mut add = |d: Value| {
                    let e = entry(&d);
                    if !defs.contains_key(&e.lib) {
                        defs.insert(e.lib.clone(), d);
                        entries.push(e)
                    }
                };
                if source == "builtin" {
                    for d in board::schematic::library()? {
                        add(d)
                    }
                } else {
                    let (list, unread) = self.project_defs()?;
                    errors = unread;
                    list.into_iter().for_each(&mut add);
                }
                page(
                    a,
                    entries
                        .iter()
                        .filter(|e| a["symbol"].as_str().is_none_or(|s| s == e.lib)),
                )?
            }
            "kicad" => {
                let mut slot = INDEX
                    .lock()
                    .map_err(|_| anyhow::anyhow!("library cache unavailable"))?;
                if refresh || slot.is_none() {
                    load(
                        &directory(true),
                        &directory(false),
                        cache_path().as_deref(),
                        &mut slot,
                    )?;
                }
                let c = slot.as_ref().unwrap();
                if a["item"] == "footprint" {
                    let mut v = footprint_page(a, c.footprints.iter())?;
                    v["revision"] = revision.clone();
                    return Ok(v);
                }
                let data = page(
                    a,
                    c.symbols
                        .iter()
                        .filter(|e| a["symbol"].as_str().is_none_or(|s| s == e.lib)),
                )?;
                drop(slot);
                if let Some(id) = a["symbol"]
                    .as_str()
                    .or_else(|| {
                        a["filter"]
                            .as_str()
                            .filter(|f| data["symbols"][0]["lib"] == *f)
                    })
                    .or_else(|| {
                        if data["total"] == 1 {
                            data["symbols"][0]["lib"].as_str()
                        } else {
                            None
                        }
                    })
                {
                    ensure!(
                        data["symbols"][0]["lib"] == id,
                        "symbol does not match this page"
                    );
                    let content = definitions(&self.root, std::iter::once(id))?;
                    defs.insert(
                        id.into(),
                        detail(content.get(id).context("missing KiCad symbol")?)?,
                    );
                }
                data
            }
            _ => anyhow::bail!("unknown library source"),
        };
        let own = if compact {
            project_footprints(&self.root)?.0
        } else {
            BTreeMap::new()
        };
        for d in result["symbols"].as_array_mut().unwrap() {
            d["source"] = json!(source);
            if compact {
                let id = d["lib"].as_str().unwrap();
                let def = defs.get(id).unwrap_or(d);
                let default = board::packages::default_footprint(def).to_string();
                let mut verified = vec![];
                if defs.contains_key(id) {
                    let mut candidates = vec![default.clone()];
                    candidates.extend(
                        own.keys()
                            .filter(|f| **f != default && board::packages::candidate(def, f))
                            .cloned(),
                    );
                    if source == "kicad"
                        && let Ok(slot) = INDEX.lock()
                        && let Some(index) = slot.as_ref()
                    {
                        candidates.extend(
                            index
                                .footprints
                                .iter()
                                .filter(|f| **f != default && board::packages::candidate(def, f))
                                .take(12)
                                .cloned(),
                        );
                    }
                    for name in candidates {
                        if !name.is_empty()
                            && let Ok(src) = footprint(&self.root, &name)
                            && board::packages::verify(def, &name, &src).is_ok()
                        {
                            verified.push(name);
                            if verified.len() == 3 {
                                break;
                            }
                        }
                    }
                }
                d.as_object_mut().unwrap().retain(|k, _| {
                    matches!(
                        k.as_str(),
                        "lib" | "pin_count" | "units" | "source" | "value" | "kind"
                    )
                });
                d["footprint"] = json!(default);
                d["verified_packages"] = json!(verified);
                continue;
            }
            if let Some((library, name)) = d["lib"]
                .as_str()
                .and_then(|s| s.split_once(':'))
                .map(|(l, n)| (l.to_owned(), n.to_owned()))
            {
                d["library_name"] = json!(library);
                d["symbol_name"] = json!(name);
            }
            if let Some(mut def) = defs.remove(d["lib"].as_str().unwrap()) {
                if !workspace {
                    board::schematic::offsets(&mut def);
                    def.as_object_mut().unwrap().remove("art");
                    def.as_object_mut().unwrap().remove("pins");
                }
                d.as_object_mut()
                    .unwrap()
                    .extend(def.as_object().unwrap().clone());
            }
        }
        result["revision"] = revision.clone();
        if !errors.is_empty() {
            result["library_errors"] = json!(errors);
        }
        if result["total"] == 0 {
            result["hint"] = match source {
                "builtin" => json!(
                    "The built-in library has only 15 generic parts. Search source kicad for real part numbers, then source project for the project's own libraries."
                ),
                "kicad" => json!(format!(
                    "Not in the installed KiCad libraries. Try a shorter part number or source project. {ADD_LIBRARY}"
                )),
                _ => json!(ADD_LIBRARY),
            };
        }
        result["note"] = json!(
            "Use full:true with exact IDs for pins_by_angle. Verified packages sample up to three numbering matches for resolved symbols. Use item packages for all. Pin xy_nm = symbol xy + offset_nm. Unit 0 pins are common. KiCad default footprints are unverified."
        );
        Ok(result)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn paging_and_cache() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let path = root.join("Demo.kicad_sym");
        let cache = root.join("index");
        let mut slot = None;
        assert!(load(root, root, None, &mut slot).is_err());
        let src=(0..30).map(|i|format!("(symbol \"S{i}\" (property \"ki_keywords\" \"amp\")(symbol \"S{i}_1_1\" (pin input line)))")).collect::<String>();
        fs::write(&path, format!("(kicad_symbol_lib {src})"))?;
        let folder = root.join("Test.pretty");
        fs::create_dir(&folder)?;
        fs::write(folder.join("A.kicad_mod"), "")?;
        load(root, root, Some(&cache), &mut slot)?;
        assert!(cache.is_file());
        let mut cold = None;
        load(root, root, Some(&cache), &mut cold)?;
        assert_eq!(cold.unwrap().symbols.len(), 30);
        let c = slot.as_ref().unwrap();
        assert_eq!(c.footprints, ["Test:A"]);
        let p = page(&json!({"filter":"AMP","pin_count":1}), c.symbols.iter())?;
        assert_eq!(p["next"], 25);
        assert_eq!(
            page(&json!({"offset":25}), c.symbols.iter())?["symbols"]
                .as_array()
                .unwrap()
                .len(),
            5
        );
        fs::write(&path, "(kicad_symbol_lib (symbol \"Changed\"))")?;
        load(root, root, Some(&cache), &mut slot)?;
        assert_eq!(slot.unwrap().symbols[0].lib, "Demo:Changed");
        Ok(())
    }
    #[test]
    #[ignore = "requires installed KiCad libraries"]
    fn installed_index() -> Result<()> {
        let mut slot = None;
        load(&directory(true), &directory(false), None, &mut slot)?;
        let c = slot.unwrap();
        println!(
            "{} symbols and {} packages",
            c.symbols.len(),
            c.footprints.len()
        );
        assert!(c.symbols.len() > 1000 && c.footprints.len() > 1000);
        assert!(
            c.symbols
                .iter()
                .any(|e| e.lib == "Amplifier_Operational:LM358" && e.units == 3)
        );
        Ok(())
    }
}
