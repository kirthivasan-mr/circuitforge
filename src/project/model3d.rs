//! The saved board as a GLB for the 3D tab: model paths, export and cache.
use super::*;
use std::sync::Mutex;

/// Bump when the export options or the path rules change.
const VERSION: &str = "1";
const CACHE_MAX: u64 = 512 << 20;

pub struct Glb {
    pub bytes: Vec<u8>,
    /// References whose 3D model KiCad could not load.
    pub missing: Vec<String>,
}

fn library() -> PathBuf {
    if let Some(p) = std::env::var_os("KICAD10_3DMODEL_DIR") {
        return p.into();
    }
    let mut roots = Vec::new();
    if let Some(prefix) = cli().parent().and_then(Path::parent) {
        roots.push(prefix.join("share/kicad/3dmodels"));
    }
    #[cfg(target_os = "linux")]
    roots.extend([
        PathBuf::from("/usr/share/kicad/3dmodels"),
        PathBuf::from("/usr/local/share/kicad/3dmodels"),
    ]);
    roots
        .iter()
        .find(|p| p.is_dir())
        .cloned()
        .unwrap_or_default()
}

/// Split `${KICAD6_3DMODEL_DIR}/rest`, `${KISYS3DMOD}/rest` or the older
/// `:KICAD6_3DMODEL_DIR:rest` into the variable and the rest.
fn standard(path: &str) -> Option<(&str, &str)> {
    let (var, rest) = if let Some(p) = path.strip_prefix("${") {
        p.split_once('}')?
    } else {
        path.strip_prefix(':')?.split_once(':')?
    };
    let known = var == "KISYS3DMOD"
        || var
            .strip_prefix("KICAD")
            .and_then(|v| v.strip_suffix("_3DMODEL_DIR"))
            .is_some_and(|v| v.chars().all(|c| c.is_ascii_digit()));
    known.then(|| (var, rest.trim_start_matches(['/', '\\'])))
}

/// Point models of earlier KiCad releases at the installed KiCad 10 library,
/// which has STEP files only. Returns the board text and a digest of the state
/// of every model file, so installing one invalidates a cached export.
fn resolve(src: &str, lib: &Path) -> (String, String) {
    let mut out = String::with_capacity(src.len());
    let mut state = String::new();
    let mut rest = src;
    const OPEN: &str = "(model \"";
    while let Some(i) = rest.find(OPEN) {
        let (head, tail) = rest.split_at(i + OPEN.len());
        out.push_str(head);
        let Some(end) = tail.find('"') else {
            rest = tail;
            break;
        };
        let path = &tail[..end];
        let mut file = PathBuf::from(path);
        let mut replacement = None;
        if let Some((var, name)) = standard(path) {
            // KiCad 10 resolves its own variable and any set in the environment.
            let set = std::env::var_os(var).map(PathBuf::from);
            let known = set.is_some() || path.starts_with("${KICAD10_3DMODEL_DIR}");
            file = set.unwrap_or_else(|| lib.into()).join(name);
            if !known || !file.is_file() {
                let stem = Path::new(name);
                let found = ["step", "stp", "wrl"]
                    .iter()
                    .map(|x| stem.with_extension(x))
                    .find(|n| lib.join(n).is_file());
                if let Some(name) = found {
                    file = lib.join(&name);
                    replacement = Some(format!(
                        "${{KICAD10_3DMODEL_DIR}}/{}",
                        name.to_string_lossy().replace('\\', "/")
                    ));
                }
            }
        }
        out.push_str(replacement.as_deref().unwrap_or(path));
        state.push_str(&format!("{path}|{}\n", stamp(&file)));
        rest = &tail[end..];
    }
    out.push_str(rest);
    (out, hash(state))
}
fn stamp(p: &Path) -> String {
    fs::metadata(p).map_or_else(
        |_| "none".into(),
        |m| format!("{} {:?}", m.len(), m.modified().ok()),
    )
}
/// References in KiCad's "Could not add 3D model for J3." lines.
fn missing(log: &str) -> Vec<String> {
    let mut refs: Vec<_> = log
        .lines()
        .filter_map(|l| {
            l.split_once("Could not add 3D model for ")?
                .1
                .trim_end()
                .strip_suffix('.')
        })
        .map(str::to_owned)
        .collect();
    refs.sort();
    refs.dedup();
    refs
}
fn valid(bytes: &[u8]) -> bool {
    bytes.len() >= 20
        && bytes.starts_with(b"glTF\x02\0\0\0")
        && u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize == bytes.len()
}
fn load(dir: &Path, key: &str) -> Option<Glb> {
    let missing = serde_json::from_slice(&fs::read(dir.join(format!("{key}.json"))).ok()?).ok()?;
    let bytes = fs::read(dir.join(format!("{key}.glb"))).ok()?;
    valid(&bytes).then_some(Glb { bytes, missing })
}
fn save(dir: &Path, key: &str, glb: &Glb) -> Result<()> {
    fs::create_dir_all(dir)?;
    for (ext, bytes) in [
        ("json", &serde_json::to_vec(&glb.missing)?),
        ("glb", &glb.bytes),
    ] {
        let mut t = tempfile::NamedTempFile::new_in(dir)?;
        t.write_all(bytes)?;
        t.persist(dir.join(format!("{key}.{ext}")))?;
    }
    // Keep the newest exports within the size limit.
    let mut files: Vec<_> = fs::read_dir(dir)?
        .filter_map(|e| {
            let path = e.ok()?.path();
            let m = path.metadata().ok()?;
            (path.extension()? == "glb").then_some((m.modified().ok()?, m.len(), path))
        })
        .collect();
    files.sort_by(|a, b| b.cmp(a));
    let mut total = 0;
    for (_, len, path) in files {
        total += len;
        if total > CACHE_MAX && path.file_stem().is_some_and(|s| s != key) {
            let _ = fs::remove_file(path.with_extension("json"));
            let _ = fs::remove_file(path);
        }
    }
    Ok(())
}

impl Project {
    /// Export the saved board. Nothing is locked, so it also works while an agent's
    /// draft is being checked. The digest shows whether a save got in between.
    pub fn glb(&self, revision: &str) -> Result<Glb> {
        // One export at a time. A repeated request waits, then reads the cache.
        static EXPORT: Mutex<()> = Mutex::new(());
        let _one = EXPORT.lock().unwrap_or_else(|e| e.into_inner());
        let t;
        {
            fs::create_dir_all(&self.store)?;
            t = tempfile::tempdir_in(&self.store)?;
            let base = t.path().join("base");
            fs::create_dir(&base)?;
            ensure!(
                tree(&self.root, Some(&base))? == revision && tree(&base, None)? == revision,
                CHANGED
            );
        }
        let board = t.path().join("base").join(&self.name);
        let (text, models) = resolve(&fs::read_to_string(&board)?, &library());
        let key = hash(format!(
            "{VERSION}\n{revision}\n{}\n{}\n{models}",
            self.name,
            stamp(&cli())
        ));
        let cache = catalog::cache_path().map(|p| p.with_file_name("board-3d"));
        if let Some(glb) = cache.as_deref().and_then(|d| load(d, &key)) {
            return Ok(glb);
        }
        // Only the disposable copy is rewritten.
        fs::write(&board, text)?;
        let out = t.path().join("board.glb");
        let log = t.path().join("export.log");
        run_kicad(
            &board,
            Some(&out),
            &[
                "pcb",
                "export",
                "glb",
                "--include-pads",
                "--include-tracks",
                "--include-zones",
                "--include-inner-copper",
                "--include-silkscreen",
                "--include-soldermask",
                "--subst-models",
            ],
            Some(&log),
        )?;
        let glb = Glb {
            bytes: fs::read(out)?,
            missing: missing(&String::from_utf8_lossy(&fs::read(log)?)),
        };
        ensure!(valid(&glb.bytes), "invalid GLB output");
        if let Some(dir) = cache
            && let Err(e) = save(&dir, &key, &glb)
        {
            eprintln!("3D cache not written: {e:#}");
        }
        Ok(glb)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_model_paths() -> Result<()> {
        let lib = tempfile::tempdir()?;
        let r = lib.path().join("R.3dshapes");
        fs::create_dir(&r)?;
        fs::write(r.join("R_0402.step"), "x")?;
        let src = r#"(a (model "${KICAD6_3DMODEL_DIR}/R.3dshapes/R_0402.wrl" (hide no))
(model ":KICAD6_3DMODEL_DIR:R.3dshapes/R_0402.step")(model "${KISYS3DMOD}/R.3dshapes/None.wrl")
(model "${KICAD10_3DMODEL_DIR}/R.3dshapes/Gone.step")(model "${KIPRJMOD}/own.step")(model "C:/x/R_0402.wrl")(text "(model \"${KISYS3DMOD}/R.3dshapes/R_0402.wrl"))"#;
        let (out, before) = resolve(src, lib.path());
        let new = "\"${KICAD10_3DMODEL_DIR}/R.3dshapes/R_0402.step\"";
        assert_eq!(out.matches(new).count(), 2);
        for kept in [
            "${KISYS3DMOD}/R.3dshapes/None.wrl",
            "${KICAD10_3DMODEL_DIR}/R.3dshapes/Gone.step",
            "${KIPRJMOD}/own.step",
            "C:/x/R_0402.wrl",
            "(model \\\"${KISYS3DMOD}/R.3dshapes/R_0402.wrl",
        ] {
            assert!(out.contains(kept), "{kept}");
        }
        assert_eq!(resolve(src, lib.path()).1, before);
        // Installing a missing model must not serve the older export.
        fs::write(r.join("None.step"), "x")?;
        assert_ne!(resolve(src, lib.path()).1, before);
        Ok(())
    }
    #[test]
    fn missing_references() {
        let log = "Could not add 3D model for J3.\r\nFile not found: x.step\r\nCould not add 3D model for J2.\nCould not add 3D model for J3.\n";
        assert_eq!(missing(log), ["J2", "J3"]);
    }
    #[test]
    fn cache_round_trip() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut bytes = b"glTF\x02\0\0\0\x14\0\0\0".to_vec();
        bytes.resize(20, 0);
        let glb = Glb {
            bytes,
            missing: vec!["J2".into()],
        };
        assert!(load(dir.path(), "k").is_none());
        save(dir.path(), "k", &glb)?;
        assert_eq!(load(dir.path(), "k").unwrap().missing, ["J2"]);
        fs::write(dir.path().join("k.glb"), "glTF")?;
        assert!(load(dir.path(), "k").is_none());
        Ok(())
    }
}
