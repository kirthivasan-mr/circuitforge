//! Change or delete a part that was imported before. Only libraries that
//! `import_part` made are touched, and a copy of every replaced file is kept.
use super::*;

const ROW: &str = "Imported";

/// The files of one imported part.
struct Own {
    symbols: PathBuf,
    footprint: PathBuf,
    module: String,
    model: Option<PathBuf>,
}
/// References that use a library, in the saved design and in the editor's draft.
#[derive(Default)]
struct Used {
    symbols: BTreeSet<String>,
    packages: BTreeSet<String>,
    board: BTreeSet<String>,
}
impl Used {
    fn all(&self) -> Vec<String> {
        let all = self.symbols.iter().chain(&self.packages).chain(&self.board);
        all.cloned().collect::<BTreeSet<_>>().into_iter().collect()
    }
}
/// A file to write, or to remove, with what it holds now.
struct Change {
    path: PathBuf,
    old: Option<Vec<u8>>,
    new: Option<Vec<u8>>,
}
impl Change {
    fn new(path: PathBuf, new: Option<Vec<u8>>) -> Result<Self> {
        Ok(Self {
            old: bytes(&path)?,
            path,
            new,
        })
    }
}
fn bytes(path: &Path) -> Result<Option<Vec<u8>>> {
    Ok(path.try_exists()?.then(|| fs::read(path)).transpose()?)
}
fn put_back(path: &Path, data: Option<&[u8]>) -> Result<()> {
    match data {
        Some(data) => atomic(path, data),
        None if path.try_exists()? => Ok(fs::remove_file(path)?),
        None => Ok(()),
    }
}
/// Write all files or none.
fn apply(changes: &[Change]) -> Result<()> {
    let mut done = vec![];
    let result = (|| -> Result<()> {
        for c in changes {
            ensure!(bytes(&c.path)? == c.old, CHANGED);
            let name = c.path.file_name().unwrap_or_default().to_string_lossy();
            put_back(&c.path, c.new.as_deref())
                .with_context(|| format!("{name} could not be changed in the project folder"))?;
            done.push(c);
        }
        Ok(())
    })();
    if result.is_err() {
        for c in done.into_iter().rev() {
            let _ = put_back(&c.path, c.old.as_deref());
        }
    }
    result
}
/// Names of the libraries that an import made, from one table.
fn rows(root: &Path, symbols: bool) -> Result<BTreeSet<String>> {
    let (table, ext) = if symbols {
        ("sym-lib-table", "kicad_sym")
    } else {
        ("fp-lib-table", "pretty")
    };
    let path = root.join(table);
    if !path.is_file() {
        return Ok(BTreeSet::new());
    }
    let src = fs::read_to_string(path)?;
    let mut out = BTreeSet::new();
    for (_, row) in lists(src.trim(), "lib")? {
        let name = field(row, "name")?;
        if field(row, "descr")? == ROW
            && checked_name(&name).is_ok()
            && field(row, "uri")? == format!("${{KIPRJMOD}}/{name}.{ext}")
        {
            out.insert(name);
        }
    }
    Ok(out)
}
fn without_row(table: &str, name: &str) -> Result<String> {
    let src = table.trim();
    let mut out = src.to_owned();
    for (r, row) in lists(src, "lib")?.into_iter().rev() {
        if field(row, "name")? == name {
            let start = src[..r.start].trim_end().len();
            out.replace_range(start..r.end, "");
        }
    }
    out.push('\n');
    Ok(out)
}
/// The reference of a footprint on the board.
fn reference(footprint: &str) -> Result<String> {
    for (_, p) in lists(footprint, "property")? {
        let w = words(p)?;
        if w.get(1).is_some_and(|k| k == "Reference") {
            return Ok(w.get(2).cloned().unwrap_or_default());
        }
    }
    Ok(String::new())
}
/// Give every copy of a footprint on the board the 3D model of its library.
fn board_models(board: &str, id: &str, shape: &str) -> Result<(String, usize)> {
    let mut out = board.to_owned();
    let mut count = 0;
    let path = words(shape)?.get(1).cloned().context("3D model")?;
    for (r, fp) in lists(board, "footprint")?.into_iter().rev() {
        if words(fp)?.get(1).is_none_or(|n| n != id) {
            continue;
        }
        let mut fp = fp.to_owned();
        // A model that was moved into place on the board keeps its position.
        match lists(&fp, "model")?.first().map(|m| m.0.clone()) {
            Some(at) => put(&mut fp, &at, 1, &quoted(&path))?,
            None => append(&mut fp, &format!("\n{shape}\n"))?,
        }
        out.replace_range(r, &fp);
        count += 1;
    }
    Ok((out, count))
}

impl Project {
    fn own(&self, name: &str) -> Result<Own> {
        ensure!(
            rows(&self.root, true)?.contains(name) && rows(&self.root, false)?.contains(name),
            "{name} was not imported with CircuitForge. Change it in KiCad"
        );
        let files = |folder: PathBuf| -> Result<Vec<PathBuf>> {
            let mut out = vec![];
            if folder.is_dir() {
                for e in fs::read_dir(folder)? {
                    out.push(e?.path());
                }
            }
            Ok(out)
        };
        let mut modules = files(self.root.join(format!("{name}.pretty")))?;
        modules.retain(|p| p.extension().is_some_and(|x| x == "kicad_mod"));
        ensure!(
            modules.len() == 1,
            "The library {name} was changed outside CircuitForge and has {} footprints. Edit it in KiCad",
            modules.len()
        );
        let footprint = modules.remove(0);
        let text = fs::read_to_string(&footprint)?;
        let prefix = format!("${{KIPRJMOD}}/{name}.3dshapes/");
        let mut model = None;
        if let Some((_, m)) = lists(text.trim(), "model")?.first() {
            model = words(m)?
                .get(1)
                .and_then(|p| p.strip_prefix(&prefix))
                .filter(|f| !f.contains(['/', '\\']))
                .map(|f| self.root.join(format!("{name}.3dshapes")).join(f))
                .filter(|p| p.is_file());
        }
        Ok(Own {
            symbols: self.root.join(format!("{name}.kicad_sym")),
            module: stem(&footprint),
            footprint,
            model,
        })
    }
    fn used(&self, name: &str) -> Result<Used> {
        let prefix = format!("{name}:");
        let mut used = Used::default();
        let mut add = |list: &Value| {
            for s in list.as_array().into_iter().flatten() {
                let has = |k: &str| s[k].as_str().is_some_and(|v| v.starts_with(&prefix));
                let r = s["ref"].as_str().unwrap_or("A part").to_owned();
                if has("lib") {
                    used.symbols.insert(r.clone());
                }
                if has("footprint") {
                    used.packages.insert(r);
                }
            }
        };
        let root = self.path().with_extension("kicad_sch");
        if root.is_file() {
            for sheet in sheets(&root)? {
                add(&board::schematic::scene(&sheet.text)?["symbols"]);
            }
        }
        let draft = self.load_draft()?;
        for doc in draft["draft"]["state"]["docs"]
            .as_array()
            .into_iter()
            .flatten()
        {
            add(&doc["symbols"]);
        }
        let board = fs::read_to_string(self.path())?;
        for (_, fp) in lists(board.trim(), "footprint")? {
            if words(fp)?.get(1).is_some_and(|n| n.starts_with(&prefix)) {
                used.board.insert(reference(fp)?);
            }
        }
        Ok(used)
    }
    /// Names of the parts that were imported and can be changed or deleted here.
    pub fn imported_parts(&self) -> Result<Value> {
        let names = rows(&self.root, true)?;
        let both: Vec<_> = names
            .intersection(&rows(&self.root, false)?)
            .cloned()
            .collect();
        Ok(json!({"parts":both}))
    }
    /// Copies of files before they are replaced or deleted, outside the design.
    fn keep(&self, name: &str, files: &[(String, Vec<u8>)]) -> Result<PathBuf> {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_millis();
        let dir = self.store.join("removed").join(format!("{name}-{now}"));
        for (file, data) in files {
            let path = dir.join(file);
            fs::create_dir_all(path.parent().context("folder")?)?;
            fs::write(path, data)?;
        }
        Ok(dir)
    }
    /// Show what a change of an imported part would do, and do it when `write` is
    /// set. Files that are not named stay as they are.
    pub fn edit_part(&self, v: &Value) -> Result<Value> {
        fs::create_dir_all(&self.store)?;
        let name = v["name"].as_str().context("library name")?;
        let _guard = if v["write"] == true {
            Some(self.lock()?)
        } else {
            None
        };
        let own = self.own(name)?;
        let used = self.used(name)?;
        let new = |key: &str| v[key].as_str().is_some_and(|s| !s.trim().is_empty());
        let path = |p: &Path| json!(crate::active::plain(p));
        let mut ask = json!({"name":name,"pick":v["pick"],
            "symbol":path(&own.symbols),"footprint":path(&own.footprint),
            "model":own.model.as_deref().map(path)});
        for key in ["symbol", "footprint", "model"] {
            if new(key) {
                ask[key] = v[key].clone();
            }
        }
        // The schematic finds the footprint by its name, so that stays.
        if !used.packages.is_empty() || !used.board.is_empty() {
            ask["module"] = json!(own.module);
        }
        let dir = tempfile::tempdir_in(&self.store)?;
        fs::create_dir(dir.path().join("work"))?;
        let (part, mut report) = read_part(&ask, dir.path())?;
        let mut problems: Vec<String> = report["problems"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|p| p.as_str().map(str::to_owned))
            .collect();
        let refs = |set: &BTreeSet<String>| listed(&set.iter().cloned().collect::<Vec<_>>());
        if new("symbol") && !used.symbols.is_empty() {
            problems.push(format!(
                "The schematic uses this symbol for {}. Delete it there and save first, or import the new files as another part.",
                refs(&used.symbols)
            ));
        }
        let changed = ["symbol", "footprint", "model"].into_iter().any(new);
        report["used"] = json!(used.all());
        let redraw = new("footprint") && !used.board.is_empty();
        let on_board = new("model") || redraw;
        report["on_board"] = json!(if on_board { used.board.len() } else { 0 });
        report["redraw"] = json!(redraw);
        report["ready"] = json!(problems.is_empty() && changed);
        report["problems"] = json!(problems);
        report["files"] = json!({
            "symbol":path(&own.symbols),"footprint":path(&own.footprint),
            "model":own.model.as_deref().map(path)
        });
        if v["write"] != true {
            return Ok(report);
        }
        ensure!(problems.is_empty(), "{}", problems.join(" "));
        ensure!(changed, "Choose a new file for this part first");

        let pretty = self.root.join(format!("{name}.pretty"));
        let target = pretty.join(format!("{}.kicad_mod", part.footprint.0));
        let mut changes = vec![];
        if let Some((from, file)) = part.model.as_ref().filter(|_| new("model")) {
            let shapes = self.root.join(format!("{name}.3dshapes"));
            fs::create_dir_all(&shapes)?;
            let to = shapes.join(file);
            changes.push(Change::new(to.clone(), Some(fs::read(from)?))?);
            if let Some(old) = own.model.filter(|old| *old != to) {
                changes.push(Change::new(old, None)?);
            }
        }
        changes.push(Change::new(
            own.symbols.clone(),
            Some(part.symbols.clone().into_bytes()),
        )?);
        changes.push(Change::new(
            target.clone(),
            Some(part.footprint.1.clone().into_bytes()),
        )?);
        if own.footprint != target {
            changes.push(Change::new(own.footprint.clone(), None)?);
        }
        let saved: Vec<_> = changes
            .iter()
            .filter(|c| c.old != c.new)
            .filter_map(|c| {
                let file = c.path.strip_prefix(&self.root).ok()?;
                Some((file.to_string_lossy().into_owned(), c.old.clone()?))
            })
            .collect();
        // Parts on the board hold their own copy of the model.
        if redraw {
            let id = format!("{name}:{}", part.footprint.0);
            let text = self.redrawn(dir.path(), &changes, &id)?;
            changes.push(Change::new(self.path(), Some(text.into_bytes()))?);
        } else if new("model")
            && !used.board.is_empty()
            && let Some((_, shape)) = lists(&part.footprint.1, "model")?.first()
        {
            let board = Change::new(self.path(), None)?;
            let text = String::from_utf8(board.old.clone().context("board")?)?;
            let id = format!("{name}:{}", part.footprint.0);
            let (text, count) = board_models(&text, &id, shape)?;
            report["on_board"] = json!(count);
            changes.push(Change {
                new: Some(text.into_bytes()),
                ..board
            });
        }
        changes.retain(|c| c.old != c.new);
        let kept = self.keep(name, &saved)?;
        apply(&changes)?;
        report["kept"] = path(&kept);
        report["changed"] = json!(true);
        Ok(report)
    }
    /// The board with the changed footprint at every part that has it. Places, nets
    /// and text stay. Tracks stay too, so those at moved pads have to be drawn again.
    fn redrawn(&self, dir: &Path, changes: &[Change], id: &str) -> Result<String> {
        let base = dir.join("base");
        fs::create_dir(&base)?;
        tree(&self.root, Some(&base))?;
        for c in changes {
            let to = base.join(c.path.strip_prefix(&self.root)?);
            if let Some(new) = &c.new {
                fs::create_dir_all(to.parent().context("folder")?)?;
                fs::write(to, new)?;
            }
        }
        let options = board::LayoutOptions {
            refresh: [id.to_owned()].into(),
            ..Default::default()
        };
        let made = self
            .populate(&base, &[], &options)
            .context("The new footprint could not be put on the board, so nothing was changed")?;
        Ok(board::tidy_references(&made.text, None)?.0)
    }
    /// Take an imported part out of the project. Its files move to a folder
    /// beside the drafts. A part that the design uses stays.
    pub fn delete_part(&self, v: &Value) -> Result<Value> {
        fs::create_dir_all(&self.store)?;
        let name = v["name"].as_str().context("library name")?;
        let _guard = self.lock()?;
        ensure!(
            rows(&self.root, true)?.contains(name) && rows(&self.root, false)?.contains(name),
            "{name} was not imported with CircuitForge. Remove it in KiCad"
        );
        let used = self.used(name)?.all();
        ensure!(
            used.is_empty(),
            "{name} cannot be deleted, because {} still uses it. Delete that from the schematic, update the PCB and save first",
            listed(&used)
        );
        let mut tables = vec![];
        for table in ["sym-lib-table", "fp-lib-table"] {
            let path = self.root.join(table);
            let text = without_row(&fs::read_to_string(&path)?, name)?;
            tables.push(Change::new(path, Some(text.into_bytes()))?);
        }
        let kept = self.keep(name, &[])?;
        fs::create_dir_all(&kept)?;
        let mut moved = vec![];
        let result = (|| -> Result<()> {
            for ext in ["kicad_sym", "pretty", "3dshapes"] {
                let file = format!("{name}.{ext}");
                let from = self.root.join(&file);
                if from.try_exists()? {
                    fs::rename(&from, kept.join(&file)).with_context(|| {
                        format!("{file} could not be removed. Close other programs that use it")
                    })?;
                    moved.push(file);
                }
            }
            apply(&tables)
        })();
        if result.is_err() {
            for file in moved {
                let _ = fs::rename(kept.join(&file), self.root.join(&file));
            }
            let _ = fs::remove_dir(&kept);
        }
        result?;
        Ok(json!({"deleted":name,"kept":crate::active::plain(&kept)}))
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{MODULE, project};
    use super::*;
    const PCB: &str = r#"(kicad_pcb (version 20260206)
 (footprint "A_B_1:My_part" (layer "F.Cu") (property "Reference" "U7") (pad "1" smd rect))
 (footprint "Other:My_part" (layer "F.Cu") (property "Reference" "U8") (pad "1" smd rect)))"#;

    #[test]
    fn a_model_can_be_added_later_and_reaches_the_board() -> Result<()> {
        let (t, p, mut ask) = project()?;
        let step = ask["model"].take();
        p.import_part(&ask)?;
        assert_eq!(p.imported_parts()?, json!({"parts":["A_B_1"]}));
        fs::write(p.path(), PCB)?;
        // Without a new file there is nothing to save.
        let now = p.edit_part(&json!({"name":"A_B_1"}))?;
        assert_eq!(
            (&now["ready"], &now["used"], &now["files"]["model"]),
            (&json!(false), &json!(["U7"]), &Value::Null)
        );
        let before = tree(&p.root, None)?;
        let edit = json!({"name":"A_B_1","model":step,"write":true});
        let mut look = edit.clone();
        look["write"] = json!(false);
        assert_eq!(p.edit_part(&look)?["ready"], true);
        assert_eq!(tree(&p.root, None)?, before, "looking writes nothing");
        assert_eq!(p.edit_part(&edit)?["on_board"], 1);
        assert!(p.root.join("A_B_1.3dshapes/body.step").is_file());
        let board = fs::read_to_string(p.path())?;
        assert_eq!(board.matches("A_B_1.3dshapes/body.step").count(), 1);
        assert!(board.contains(r#""U8") (pad "1" smd rect)))"#), "{board}");
        // Another model replaces it, and a position set on the board stays.
        fs::write(
            p.path(),
            board.replace("(offset (xyz 0 0 0))", "(offset (xyz 1 2 3))"),
        )?;
        let next = t.path().join("next.wrl");
        fs::write(&next, "#VRML")?;
        let edit = json!({"name":"A_B_1","model":next,"write":true});
        let kept = PathBuf::from(p.edit_part(&edit)?["kept"].as_str().unwrap());
        let board = fs::read_to_string(p.path())?;
        assert!(board.contains("A_B_1.3dshapes/next.wrl") && board.contains("(xyz 1 2 3)"));
        assert!(!p.root.join("A_B_1.3dshapes/body.step").exists());
        assert!(kept.join("A_B_1.3dshapes/body.step").is_file());
        // Without a schematic the footprint on the board cannot be drawn again.
        let now = tree(&p.root, None)?;
        let mut edit = ask.clone();
        edit["name"] = json!("A_B_1");
        edit["symbol"] = Value::Null;
        let e = p.edit_part(&edit).unwrap_err().to_string();
        assert!(e.contains("nothing was changed"), "{e}");
        assert_eq!(tree(&p.root, None)?, now);
        Ok(())
    }
    #[test]
    fn an_unused_part_gets_new_files_or_is_deleted() -> Result<()> {
        let (t, p, ask) = project()?;
        let clean = tree(&p.root, None)?;
        p.import_part(&ask)?;
        let other = t.path().join("Wide.kicad_mod");
        fs::write(&other, MODULE.replace("(at 1 0)", "(at 4 0)"))?;
        let edit = json!({"name":"A_B_1","footprint":other,"write":true});
        p.edit_part(&edit)?;
        let wide = fs::read_to_string(p.root.join("A_B_1.pretty/Wide.kicad_mod"))?;
        assert!(wide.contains("(at 4 0)") && wide.contains("A_B_1.3dshapes/body.step"));
        assert!(!p.root.join("A_B_1.pretty/My_part.kicad_mod").exists());
        let sym = fs::read_to_string(p.root.join("A_B_1.kicad_sym"))?;
        assert!(sym.contains(r#""A_B_1:Wide""#));
        // Files that do not fit are refused, and nothing changes.
        let now = tree(&p.root, None)?;
        fs::write(&other, MODULE.replace("(pad \"2\"", "(pad \"3\""))?;
        assert!(p.edit_part(&edit).is_err());
        assert_eq!(tree(&p.root, None)?, now);

        // A part on the board or in the unsaved draft is not deleted.
        let gone = json!({"name":"A_B_1"});
        let empty = fs::read(p.path())?;
        fs::write(p.path(), PCB)?;
        let e = p.delete_part(&gone).unwrap_err().to_string();
        assert!(e.contains("U7 still uses it"), "{e}");
        fs::write(p.path(), &empty)?;
        let draft = json!({"state":{"docs":[{"symbols":[{"ref":"U9","lib":"A_B_1:A/B 1"}]}]}});
        p.save_draft(&tree(&p.root, None)?, &draft)?;
        let e = p.delete_part(&gone).unwrap_err().to_string();
        assert!(e.contains("U9 still uses it"), "{e}");
        assert_eq!(tree(&p.root, None)?, now);
        p.discard_draft()?;

        let kept = PathBuf::from(p.delete_part(&gone)?["kept"].as_str().unwrap());
        assert!(kept.join("A_B_1.pretty/Wide.kicad_mod").is_file());
        for table in ["sym-lib-table", "fp-lib-table"] {
            let src = fs::read_to_string(p.root.join(table))?;
            assert!(table_names(src.trim())?.is_empty(), "{src}");
            fs::remove_file(p.root.join(table))?;
        }
        assert_eq!(tree(&p.root, None)?, clean);
        assert!(p.delete_part(&gone).is_err() && p.edit_part(&edit).is_err());
        Ok(())
    }
    #[test]
    fn other_libraries_are_never_touched() -> Result<()> {
        let (_t, p, ask) = project()?;
        p.import_part(&ask)?;
        let table = p.root.join("sym-lib-table");
        let src = fs::read_to_string(&table)?;
        fs::write(&table, src.replace("Imported", "My own"))?;
        let before = tree(&p.root, None)?;
        assert_eq!(p.imported_parts()?, json!({"parts":[]}));
        for name in ["A_B_1", "CircuitForge", "../up"] {
            assert!(p.delete_part(&json!({"name":name})).is_err());
            assert!(p.edit_part(&json!({"name":name,"write":true})).is_err());
        }
        assert_eq!(tree(&p.root, None)?, before);
        Ok(())
    }
}
