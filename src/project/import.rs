//! Import a downloaded symbol and footprint as a library of the project. Only
//! new files and rows in the library tables are written, never the design.
use super::*;
use crate::active::atomic;
use board::catalog::{detail, resolve, scan};
use std::{collections::BTreeSet, ops::Range};

mod own;
mod unzip;

/// File formats that KiCad 9 and 10 write. Older ones are converted by KiCad.
const SYMBOLS: &str = "20241209";
const FOOTPRINTS: &str = "20241229";

/// Direct children of the list `s`, which starts at its opening bracket.
fn kids(s: &str) -> Result<Vec<Range<usize>>> {
    let b = s.as_bytes();
    ensure!(b.first() == Some(&b'('), "this is not a KiCad file");
    let (mut out, mut depth, mut start, mut i) = (vec![], 0usize, 0, 0);
    while i < b.len() {
        let at = i;
        match b[i] {
            b'(' => {
                if depth == 1 {
                    start = at;
                }
                depth += 1;
                i += 1;
            }
            b')' => {
                depth -= 1;
                i += 1;
                match depth {
                    0 => return Ok(out),
                    1 => out.push(start..i),
                    _ => (),
                }
            }
            b'"' => {
                i += 1;
                while b.get(i).is_some_and(|c| *c != b'"') {
                    i += if b[i] == b'\\' { 2 } else { 1 };
                }
                i += 1;
                if depth == 1 {
                    out.push(at..i.min(b.len()));
                }
            }
            c if c.is_ascii_whitespace() => i += 1,
            _ => {
                while b
                    .get(i)
                    .is_some_and(|c| !c.is_ascii_whitespace() && !b"()\"".contains(c))
                {
                    i += 1;
                }
                if depth == 1 {
                    out.push(at..i);
                }
            }
        }
    }
    anyhow::bail!("the file is incomplete. Download it again")
}
/// The words of a list, without quotes. Lists inside it are kept as text.
fn words(s: &str) -> Result<Vec<String>> {
    Ok(kids(s)?
        .into_iter()
        .map(|r| serde_json::from_str(&s[r.clone()]).unwrap_or_else(|_| s[r].to_owned()))
        .collect())
}
/// Direct child lists called `tag`.
fn lists<'a>(s: &'a str, tag: &str) -> Result<Vec<(Range<usize>, &'a str)>> {
    let mut out = vec![];
    for r in kids(s)? {
        let item = &s[r.clone()];
        if item.starts_with('(') && words(item)?.first().is_some_and(|t| t == tag) {
            out.push((r, item));
        }
    }
    Ok(out)
}
fn field(s: &str, tag: &str) -> Result<String> {
    Ok(match lists(s, tag)?.first() {
        Some((_, item)) => words(item)?.get(1).cloned().unwrap_or_default(),
        None => String::new(),
    })
}
fn quoted(s: &str) -> String {
    json!(s).to_string()
}
/// Replace child `index` of the list at `at`.
fn put(s: &mut String, at: &Range<usize>, index: usize, text: &str) -> Result<()> {
    let r = kids(&s[at.clone()])?
        .get(index)
        .cloned()
        .context("the file is incomplete. Download it again")?;
    s.replace_range(at.start + r.start..at.start + r.end, text);
    Ok(())
}
/// Add text before the closing bracket.
fn append(s: &mut String, text: &str) -> Result<()> {
    let end = s
        .rfind(')')
        .context("the file is incomplete. Download it again")?;
    s.insert_str(end, text);
    Ok(())
}
/// A name that is safe as a file, a folder and a library.
fn safe(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || "_-+.".contains(c) {
                c
            } else {
                '_'
            }
        })
        .take(80)
        .collect();
    s.trim_matches(['.', '_']).to_owned()
}
fn checked_name(name: &str) -> Result<()> {
    const DEVICES: [&str; 6] = ["CON", "PRN", "AUX", "NUL", "COM", "LPT"];
    let stem = name.split('.').next().unwrap_or("").to_ascii_uppercase();
    let stem = stem.trim_end_matches(|c: char| c.is_ascii_digit());
    ensure!(
        !name.is_empty() && name == safe(name) && !DEVICES.contains(&stem),
        "The library name can have letters, numbers and _ - + . up to 80 characters"
    );
    Ok(())
}
/// Read one of the user's files, given as a path.
fn file(path: &str, what: &str, kinds: &[&str], help: &str) -> Result<PathBuf> {
    let path = PathBuf::from(path.trim().trim_matches('"'));
    ensure!(
        path.is_absolute(),
        "Choose the {what}, or paste its full path"
    );
    let ext = path
        .extension()
        .map(|x| x.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    ensure!(
        kinds.contains(&ext.as_str()),
        "{name} is not a {what}. {help}"
    );
    let meta = fs::metadata(&path).with_context(|| format!("{name} was not found"))?;
    ensure!(meta.is_file(), "{name} is not a file");
    ensure!(meta.len() <= 64 << 20, "{name} is larger than 64 MB");
    Ok(path)
}
fn stem(path: &Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}
fn text(path: &Path, what: &str) -> Result<String> {
    fs::read_to_string(path)
        .with_context(|| format!("The {what} cannot be read. It may be damaged. Download it again"))
}
/// The symbol library in a format CircuitForge edits.
fn symbol_file(path: &Path, dir: &Path) -> Result<(String, bool)> {
    let old = path
        .extension()
        .is_some_and(|x| x.eq_ignore_ascii_case("lib"));
    if !old {
        let src = text(path, "symbol file")?;
        let src = src.trim();
        ensure!(
            src.starts_with("(kicad_symbol_lib"),
            "This is not a KiCad symbol library. Download the part again and choose KiCad as the format"
        );
        if field(src, "version")?.as_str() >= SYMBOLS {
            return Ok((src.to_owned(), false));
        }
    }
    let input = dir
        .join("work")
        .join(if old { "in.lib" } else { "in.kicad_sym" });
    fs::copy(path, &input)?;
    let out = dir.join("out.kicad_sym");
    run_kicad(&input, Some(&out), &["sym", "upgrade", "--force"], None).context(
        "KiCad could not convert this old symbol file. Open it in KiCad's Symbol Editor and save it as .kicad_sym",
    )?;
    Ok((text(&out, "symbol file")?.trim().to_owned(), true))
}
fn footprint_file(path: &Path, dir: &Path) -> Result<(String, bool)> {
    let src = text(path, "footprint file")?;
    let src = src.trim();
    ensure!(
        src.starts_with("(footprint") || src.starts_with("(module"),
        "This is not a KiCad footprint. Download the part again and choose KiCad as the format"
    );
    if src.starts_with("(footprint") && field(src, "version")?.as_str() >= FOOTPRINTS {
        return Ok((src.to_owned(), false));
    }
    let lib = dir.join("work").join("in.pretty");
    fs::create_dir(&lib)?;
    fs::write(lib.join("part.kicad_mod"), src)?;
    run_kicad(&lib, None, &["fp", "upgrade", "--force"], None).context(
        "KiCad could not convert this old footprint. Open it in KiCad's Footprint Editor and save it again",
    )?;
    let made = fs::read_dir(&lib)?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .find(|p| p.extension().is_some_and(|x| x == "kicad_mod"))
        .context("KiCad could not convert this old footprint")?;
    Ok((text(&made, "footprint")?.trim().to_owned(), true))
}
/// Give a footprint without a usable courtyard one around its pads and body.
/// Placement and KiCad's overlap check need it.
fn courtyard(fp: &mut String) -> Result<bool> {
    let mut points: Vec<[f64; 2]> = vec![];
    let mut drop = vec![];
    for r in kids(fp)? {
        let item = &fp[r.clone()];
        if !item.starts_with('(') {
            continue;
        }
        let tag = words(item)?.first().cloned().unwrap_or_default();
        let xy = |s: &str| -> Option<[f64; 2]> {
            let w = words(s).ok()?;
            Some([w.get(1)?.parse().ok()?, w.get(2)?.parse().ok()?])
        };
        let get = |key: &str| -> Result<Option<[f64; 2]>> {
            Ok(lists(item, key)?.first().and_then(|(_, s)| xy(s)))
        };
        if tag == "pad" {
            if let (Some(at), Some(size)) = (get("at")?, get("size")?) {
                let half = size[0].hypot(size[1]) / 2.;
                points.push(at.map(|v| v - half));
                points.push(at.map(|v| v + half));
            }
        } else if tag.starts_with("fp_") {
            let layer = field(item, "layer")?;
            if layer == "F.CrtYd" {
                if tag != "fp_poly" {
                    return Ok(false);
                }
                drop.push(r.clone());
            } else if layer != "F.Fab" {
                continue;
            }
            points.extend(get("start")?);
            points.extend(get("end")?);
            for (_, pts) in lists(item, "pts")? {
                points.extend(lists(pts, "xy")?.iter().filter_map(|(_, s)| xy(s)));
            }
        }
    }
    ensure!(!points.is_empty(), "This footprint has no pads");
    for r in drop.into_iter().rev() {
        fp.replace_range(r, "");
    }
    let edge = |i: usize, sign: f64| {
        let far = points
            .iter()
            .map(|p| p[i] * sign)
            .fold(f64::NEG_INFINITY, f64::max);
        sign * ((far + 0.25) * 100.).ceil() / 100.
    };
    let rect = format!(
        "\n(fp_rect (start {} {}) (end {} {}) (stroke (width 0.05) (type solid)) (fill no) (layer \"F.CrtYd\"))",
        edge(0, -1.),
        edge(1, -1.),
        edge(0, 1.),
        edge(1, 1.)
    );
    append(fp, &rect)?;
    Ok(true)
}
fn model(fp: &mut String, name: &str, file: &str) -> Result<()> {
    let path = quoted(&format!("${{KIPRJMOD}}/{name}.3dshapes/{file}"));
    let first = lists(fp, "model")?.first().map(|m| m.0.clone());
    if let Some(at) = first {
        return put(fp, &at, 1, &path);
    }
    append(
        fp,
        &format!(
            "\n(model {path} (offset (xyz 0 0 0)) (scale (xyz 1 1 1)) (rotate (xyz 0 0 0)))\n"
        ),
    )
}
/// Names in a library table, whatever kind of path they have.
fn table_names(src: &str) -> Result<Vec<String>> {
    lists(src, "lib")?
        .iter()
        .map(|(_, l)| field(l, "name"))
        .collect()
}
/// A library table with one more row.
fn with_row(old: Option<&str>, symbols: bool, name: &str) -> Result<String> {
    let (tag, uri) = if symbols {
        ("sym_lib_table", format!("{name}.kicad_sym"))
    } else {
        ("fp_lib_table", format!("{name}.pretty"))
    };
    let mut table = match old {
        Some(t) => t.trim().to_owned(),
        None => format!("({tag}\n  (version 7)\n)"),
    };
    ensure!(
        table.starts_with(&format!("({tag}")) && kids(&table).is_ok(),
        "The project's library table is damaged. Open the project in KiCad and repair it in Preferences, Manage Libraries"
    );
    append(
        &mut table,
        &format!(
            "  (lib (name {})(type \"KiCad\")(uri \"${{KIPRJMOD}}/{uri}\")(options \"\")(descr \"Imported\"))\n",
            quoted(name)
        ),
    )?;
    table.push('\n');
    Ok(table)
}
fn listed(items: &[String]) -> String {
    const MOST: usize = 12;
    let mut out = items[..items.len().min(MOST)].join(", ");
    if items.len() > MOST {
        out += &format!(" and {} more", items.len() - MOST);
    }
    out
}

/// What an import will write.
struct Part {
    name: String,
    symbols: String,
    footprint: (String, String),
    model: Option<(PathBuf, String)>,
}

impl Project {
    /// Show what an import would do, and do it when `write` is set.
    pub fn import_part(&self, v: &Value) -> Result<Value> {
        fs::create_dir_all(&self.store)?;
        let dir = tempfile::tempdir_in(&self.store)?;
        fs::create_dir(dir.path().join("work"))?;
        let (part, mut report) = read_part(v, dir.path())?;
        // Two imports at the same time could pick the same name.
        let _guard = if v["write"] == true {
            Some(self.lock()?)
        } else {
            None
        };
        if let Err(e) = self.name_is_free(&part.name) {
            report["problems"]
                .as_array_mut()
                .unwrap()
                .push(json!(format!("{e:#}")));
        }
        let problems = report["problems"].as_array().cloned().unwrap_or_default();
        report["ready"] = json!(problems.is_empty());
        if v["write"] != true {
            return Ok(report);
        }
        if !problems.is_empty() {
            let all: Vec<_> = problems.iter().filter_map(Value::as_str).collect();
            anyhow::bail!("{}", all.join(" "));
        }
        self.write_part(&part, dir.path())?;
        report["imported"] = json!(true);
        Ok(report)
    }
    fn name_is_free(&self, name: &str) -> Result<()> {
        let taken = |other: &str| other.eq_ignore_ascii_case(name);
        for table in ["sym-lib-table", "fp-lib-table"] {
            let path = self.root.join(table);
            if path.try_exists()? {
                let names = table_names(fs::read_to_string(&path)?.trim()).with_context(|| {
                    format!("The project's {table} is damaged. Repair it in KiCad first")
                })?;
                ensure!(
                    !names.iter().any(|n| taken(n)),
                    "This project already has a library called {name}. Nothing was replaced. Choose another library name."
                );
            }
        }
        for ext in ["kicad_sym", "pretty", "3dshapes"] {
            ensure!(
                !self.root.join(format!("{name}.{ext}")).try_exists()?,
                "The project folder already has {name}.{ext}. Nothing was replaced. Choose another library name."
            );
        }
        // A project library hides an installed one with the same name.
        if let Some(share) = cli().parent().and_then(Path::parent) {
            let share = share.join("share/kicad");
            ensure!(
                !share.join(format!("symbols/{name}.kicad_sym")).exists()
                    && !share.join(format!("footprints/{name}.pretty")).exists(),
                "KiCad already has a library called {name}. Choose another library name."
            );
        }
        Ok(())
    }
    /// Everything is prepared beside the project first. If a step fails, the
    /// steps before it are taken back.
    fn write_part(&self, part: &Part, dir: &Path) -> Result<()> {
        let name = &part.name;
        let ready = dir.join("ready");
        fs::create_dir(&ready)?;
        let pretty = format!("{name}.pretty");
        let mut files = vec![format!("{name}.kicad_sym"), pretty.clone()];
        fs::write(ready.join(&files[0]), &part.symbols)?;
        fs::create_dir(ready.join(&pretty))?;
        fs::write(
            ready
                .join(&pretty)
                .join(format!("{}.kicad_mod", part.footprint.0)),
            &part.footprint.1,
        )?;
        if let Some((from, file)) = &part.model {
            let shapes = format!("{name}.3dshapes");
            fs::create_dir(ready.join(&shapes))?;
            fs::copy(from, ready.join(&shapes).join(file))?;
            files.push(shapes);
        }
        let mut tables = vec![];
        for (file, symbols) in [("sym-lib-table", true), ("fp-lib-table", false)] {
            let path = self.root.join(file);
            let old = path
                .try_exists()?
                .then(|| fs::read_to_string(&path))
                .transpose()?;
            let new = with_row(old.as_deref(), symbols, name)?;
            tables.push((path, old, new));
        }
        let (mut moved, mut rows) = (vec![], vec![]);
        let result = (|| -> Result<()> {
            for file in &files {
                let to = self.root.join(file);
                ensure!(
                    !to.try_exists()?,
                    "The project folder already has {file}. Nothing was replaced."
                );
                fs::rename(ready.join(file), &to)
                    .with_context(|| format!("{file} could not be saved in the project folder"))?;
                moved.push(file);
            }
            for (path, old, new) in &tables {
                let now = path
                    .try_exists()?
                    .then(|| fs::read_to_string(path))
                    .transpose()?;
                ensure!(now == *old, CHANGED);
                atomic(path, new.as_bytes())?;
                rows.push((path, old));
            }
            Ok(())
        })();
        if result.is_err() {
            for (path, old) in rows {
                let _ = match old {
                    Some(old) => atomic(path, old.as_bytes()),
                    None => fs::remove_file(path).map_err(Into::into),
                };
            }
            // Back into the scratch folder, which is deleted.
            for file in moved {
                let _ = fs::rename(self.root.join(file), ready.join(file));
            }
        }
        result
    }
}

/// Read the user's files and compare the symbol with the footprint.
fn read_part(v: &Value, dir: &Path) -> Result<(Part, Value)> {
    let (v, zip) = &unzip::open(v, dir)?;
    let (part, mut report) = read_files(v, dir)?;
    report["zip"] = zip.clone();
    Ok((part, report))
}
fn read_files(v: &Value, dir: &Path) -> Result<(Part, Value)> {
    let get = |key: &str| v[key].as_str().map(str::trim).unwrap_or_default();
    let symbol_path = file(
        get("symbol"),
        "KiCad symbol file (.kicad_sym)",
        &["kicad_sym", "lib"],
        "Download the part for KiCad. For a file from another program use Import in KiCad's Symbol Editor and save it as .kicad_sym",
    )?;
    let footprint_path = file(
        get("footprint"),
        "KiCad footprint file (.kicad_mod)",
        &["kicad_mod"],
        "Download the part for KiCad. For a file from another program use Import in KiCad's Footprint Editor and save it as .kicad_mod",
    )?;
    let (library, old_symbol) = symbol_file(&symbol_path, dir)?;
    let (mut fp, old_footprint) = footprint_file(&footprint_path, dir)?;
    let entries = scan("part", &library).context("The symbol file cannot be read")?;
    ensure!(!entries.is_empty(), "This symbol file has no symbols");
    let names: Vec<_> = entries
        .iter()
        .filter_map(|e| e.lib.split_once(':').map(|p| p.1.to_owned()))
        .collect();
    let symbol = match get("pick") {
        s if names.iter().any(|n| n == s) => s.to_owned(),
        _ => names[0].clone(),
    };
    ensure!(
        !symbol.contains([':', '"', '\\']) && !symbol.chars().any(char::is_control),
        "The symbol name {symbol:?} has characters KiCad does not accept"
    );
    let name = match get("name") {
        "" => safe(&symbol),
        s => s.to_owned(),
    };
    checked_name(&name)?;
    // A changed part can keep the footprint name that the design refers to.
    let module = match get("module") {
        "" => safe(&stem(&footprint_path)),
        name => name.to_owned(),
    };
    checked_name(&module).context("The footprint file needs a plain file name")?;
    let mut notes = vec![];
    if old_symbol || old_footprint {
        notes.push("KiCad converts these files from an older format.".to_owned());
    }

    // The footprint: its new name, no groups, a courtyard and the 3D model.
    let whole = 0..fp.len();
    put(&mut fp, &whole, 1, &quoted(&module))?;
    let groups: Vec<_> = lists(&fp, "group")?.into_iter().map(|g| g.0).collect();
    for r in groups.into_iter().rev() {
        fp.replace_range(r, "");
    }
    if courtyard(&mut fp)? {
        notes.push("The footprint has no usable courtyard. One is added around its pads.".into());
    }
    let shape = if get("model").is_empty() {
        let missing = lists(&fp, "model")?.iter().any(|(_, m)| {
            words(m).is_ok_and(|w| w.get(1).is_some_and(|p| !p.starts_with("${KICAD")))
        });
        if missing {
            notes
                .push("The footprint names a 3D model. Add that file here to see it in 3D.".into());
        }
        None
    } else {
        let path = file(
            get("model"),
            "3D model (.step, .stp or .wrl)",
            &["step", "stp", "wrl"],
            "Choose one of these formats or leave the field empty",
        )?;
        let ext = path
            .extension()
            .unwrap()
            .to_string_lossy()
            .to_ascii_lowercase();
        let base = safe(&stem(&path));
        let file = format!("{}.{ext}", if base.is_empty() { &module } else { &base });
        model(&mut fp, &name, &file)?;
        Some((path, file))
    };

    // The symbol alone in its library, linked to the footprint.
    let id = format!("{name}:{symbol}");
    let link = format!("{name}:{module}");
    let mut part = resolve(&id, &library).context("The symbol cannot be read")?;
    let property = lists(&part, "property")?
        .into_iter()
        .find(|(_, p)| words(p).is_ok_and(|w| w.get(1).is_some_and(|k| k == "Footprint")))
        .map(|(r, _)| r);
    match property {
        Some(at) => put(&mut part, &at, 2, &quoted(&link))?,
        None => append(
            &mut part,
            &format!(
                "\n(property \"Footprint\" {} (at 0 0 0) (effects (font (size 1.27 1.27)) (hide yes)))",
                quoted(&link)
            ),
        )?,
    }
    let def = detail(&part)?;
    let whole = 0..part.len();
    put(&mut part, &whole, 1, &quoted(&symbol))?;
    let symbols = format!(
        "(kicad_symbol_lib (version {}) (generator \"CircuitForge\")\n{part}\n)\n",
        field(&library, "version")?
    );

    // Pins against pads.
    let mut pads = BTreeSet::new();
    for (_, pad) in lists(&fp, "pad")? {
        pads.insert(words(pad)?.get(1).cloned().unwrap_or_default());
    }
    pads.remove("");
    let pins: Vec<(String, String)> = def["pins"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|p| {
            let get = |k: &str| p[k].as_str().unwrap_or_default().to_owned();
            (get("number"), get("name"))
        })
        .collect();
    let numbers: BTreeSet<_> = pins.iter().map(|p| p.0.clone()).collect();
    let missing: Vec<_> = numbers.difference(&pads).cloned().collect();
    let extra: Vec<_> = pads.difference(&numbers).cloned().collect();
    let mut problems = vec![];
    if !missing.is_empty() {
        problems.push(format!(
            "The footprint has no pad for pin {}.",
            listed(&missing)
        ));
    }
    if !extra.is_empty() {
        problems.push(format!("The symbol has no pin for pad {}.", listed(&extra)));
    }
    if !problems.is_empty() {
        problems.push("Choose files that belong together, or correct the numbers in KiCad.".into());
    } else if def["power"] == true {
        problems.push("This is a power symbol. It has no footprint.".into());
    } else if let Err(e) = board::packages::verify(&def, &link, &fp) {
        problems.push(format!("The footprint cannot be used: {e:#}."));
    }
    if def["prefix"].as_str().unwrap_or_default().is_empty() {
        problems.push("The symbol has no reference letter, such as U. Add one in KiCad.".into());
    }
    let report = json!({
        "symbols":names,"symbol":symbol,"name":name,"lib":id,"footprint":module,
        "description":def["description"],
        "pins":pins.iter().map(|(number, name)| json!({"number":number,"name":name,"pad":pads.contains(number)})).collect::<Vec<_>>(),
        "pads":pads.len(),"missing":missing,"extra":extra,"problems":problems,"notes":notes,
        "model":shape.as_ref().map(|m| &m.1)
    });
    let part = Part {
        name,
        symbols,
        footprint: (module, fp),
        model: shape,
    };
    Ok((part, report))
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    const SYMBOL: &str = r#"(kicad_symbol_lib (version 20241209) (generator "t")
 (symbol "A/B 1" (property "Reference" "U")(property "Value" "a \"b\" (c")(property "Footprint" "")
  (symbol "A/B 1_1_1" (pin input line (name "IN")(number "1")) (pin input line (name "OUT")(number "2")))))"#;
    pub(super) const MODULE: &str = r#"(footprint "Old:Name" (version 20241229) (layer "F.Cu")
 (property "Reference" "REF**")(pad "1" smd rect (at -1 0) (size 0.8 1))(pad "2" smd rect (at 1 0) (size 0.8 1)))"#;
    pub(super) fn project() -> Result<(tempfile::TempDir, Project, Value)> {
        let t = tempfile::tempdir()?;
        let root = t.path().join("Demo");
        fs::create_dir(&root)?;
        fs::write(root.join("Demo.kicad_pcb"), "(kicad_pcb)")?;
        fs::write(t.path().join("s.kicad_sym"), SYMBOL)?;
        fs::write(t.path().join("My part.kicad_mod"), MODULE)?;
        fs::write(t.path().join("body.STEP"), "ISO")?;
        let at = |f: &str| t.path().join(f).to_string_lossy().into_owned();
        let ask = json!({"symbol":at("s.kicad_sym"),"footprint":at("My part.kicad_mod"),"model":at("body.STEP"),"write":true});
        let p = Project::new(root.join("Demo.kicad_pcb").to_str().unwrap())?.live()?;
        Ok((t, p, ask))
    }
    #[test]
    fn writes_a_linked_library_once() -> Result<()> {
        let (_t, p, ask) = project()?;
        let before = p.state()?;
        let r = p.import_part(&ask)?;
        assert_eq!(
            (&r["name"], &r["footprint"]),
            (&json!("A_B_1"), &json!("My_part"))
        );
        // The design itself is untouched, only the folder changed.
        let after = p.state()?;
        assert_eq!(before["design"], after["design"]);
        assert_ne!(before["revision"], after["revision"]);
        let sym = fs::read_to_string(p.root.join("A_B_1.kicad_sym"))?;
        assert!(sym.contains(r#"(symbol "A/B 1""#) && sym.contains(r#""A_B_1:My_part""#));
        assert_eq!(scan("A_B_1", &sym)?[0].value, "a \"b\" (c");
        let fp = fs::read_to_string(p.root.join("A_B_1.pretty/My_part.kicad_mod"))?;
        assert!(fp.contains("${KIPRJMOD}/A_B_1.3dshapes/body.step") && fp.contains("F.CrtYd"));
        assert!(p.root.join("A_B_1.3dshapes/body.step").is_file());
        for table in ["sym-lib-table", "fp-lib-table"] {
            let src = fs::read_to_string(p.root.join(table))?;
            assert_eq!(board::catalog::project_table(&src)?.len(), 1, "{src}");
        }
        // The same name is never replaced. Another name joins the tables.
        let again = p.import_part(&ask).unwrap_err().to_string();
        assert!(again.contains("already has a library called"), "{again}");
        let mut other = ask.clone();
        other["name"] = json!("Second");
        p.import_part(&other)?;
        let src = fs::read_to_string(p.root.join("fp-lib-table"))?;
        assert_eq!(table_names(src.trim())?, ["A_B_1", "Second"]);
        Ok(())
    }
    #[test]
    fn refusals_leave_nothing_behind() -> Result<()> {
        let (t, p, mut ask) = project()?;
        let before = tree(&p.root, None)?;
        for bad in ["../up", "a:b", "CON", "x/y", "COM1.a"] {
            ask["name"] = json!(bad);
            assert!(p.import_part(&ask).is_err(), "{bad}");
        }
        ask["name"] = json!("Good");
        // A damaged table is refused before anything is written.
        fs::write(p.root.join("fp-lib-table"), "(fp_lib_table")?;
        assert!(p.import_part(&ask).is_err());
        fs::remove_file(p.root.join("fp-lib-table"))?;
        // The second table cannot be replaced: the files and the first row go away again.
        #[cfg(windows)]
        {
            let table = p.root.join("fp-lib-table");
            fs::write(&table, "(fp_lib_table (version 7))")?;
            let mut mode = fs::metadata(&table)?.permissions();
            mode.set_readonly(true);
            fs::set_permissions(&table, mode.clone())?;
            assert!(p.import_part(&ask).is_err());
            #[allow(clippy::permissions_set_readonly_false)]
            mode.set_readonly(false);
            fs::set_permissions(&table, mode)?;
            fs::remove_file(&table)?;
            assert_eq!(tree(&p.root, None)?, before);
        }
        let mod3 = t.path().join("three.kicad_mod");
        fs::write(&mod3, MODULE.replace("(pad \"2\"", "(pad \"3\""))?;
        ask["footprint"] = json!(mod3);
        ask["write"] = json!(false);
        let r = p.import_part(&ask)?;
        assert_eq!(
            (&r["missing"], &r["extra"], &r["ready"]),
            (&json!(["2"]), &json!(["3"]), &json!(false))
        );
        ask["write"] = json!(true);
        assert!(p.import_part(&ask).is_err());
        ask["symbol"] = json!(t.path().join("part.olb"));
        let e = p.import_part(&ask).unwrap_err().to_string();
        assert!(e.contains("Symbol Editor"), "{e}");
        assert_eq!(tree(&p.root, None)?, before);
        Ok(())
    }
}
