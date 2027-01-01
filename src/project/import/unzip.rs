//! Take a symbol, a footprint and a 3D model out of a downloaded ZIP. Only files of
//! these kinds are written, under a plain name in our own folder, so a path in the
//! ZIP cannot reach another place.
use super::*;
use crate::project::archive::crc32;

const LARGEST: usize = 64 << 20;
const MOST_FILES: usize = 20_000;
/// Best format first.
const KINDS: [(&str, &[&str]); 3] = [
    ("symbol", &["kicad_sym", "lib"]),
    ("footprint", &["kicad_mod"]),
    ("model", &["step", "stp", "wrl"]),
];

struct Entry {
    name: String,
    method: u16,
    crc: u32,
    packed: usize,
    size: usize,
    offset: usize,
}
fn number(b: &[u8], at: usize, len: usize) -> Result<usize> {
    let bytes = b.get(at..at + len).context("The ZIP file is cut off")?;
    Ok(bytes.iter().rev().fold(0, |n, &x| n << 8 | usize::from(x)))
}
fn entries(b: &[u8]) -> Result<Vec<Entry>> {
    // The directory's end record is last, before a comment of up to 64 KB.
    let end = (b.len().saturating_sub(65_557)..b.len().saturating_sub(21))
        .rev()
        .find(|&i| b[i..].starts_with(b"PK\x05\x06"))
        .context("This is not a ZIP file, or the download was cut off. Download it again")?;
    let count = number(b, end + 10, 2)?;
    let mut at = number(b, end + 16, 4)?;
    ensure!(
        count <= MOST_FILES && at != 0xffff_ffff,
        "This ZIP is too large for one part"
    );
    let mut out = vec![];
    for _ in 0..count {
        ensure!(
            number(b, at, 4)? == 0x0201_4b50,
            "The ZIP file is damaged. Download it again"
        );
        let [name, extra, comment] =
            [28, 30, 32].map(|k| number(b, at + k, 2).unwrap_or(usize::MAX >> 8));
        let raw = b
            .get(at + 46..at + 46 + name)
            .context("The ZIP file is cut off")?;
        let entry = Entry {
            name: String::from_utf8_lossy(raw).replace('\\', "/"),
            method: number(b, at + 10, 2)? as u16,
            crc: number(b, at + 16, 4)? as u32,
            packed: number(b, at + 20, 4)?,
            size: number(b, at + 24, 4)?,
            offset: number(b, at + 42, 4)?,
        };
        let locked = number(b, at + 8, 2)? & 1 == 1;
        at += 46 + name + extra + comment;
        if entry.name.ends_with('/') || entry.name.starts_with("__MACOSX/") {
            continue;
        }
        ensure!(
            !locked,
            "This ZIP has a password. Unpack it first and choose the files"
        );
        out.push(entry);
    }
    Ok(out)
}
fn unpack(b: &[u8], e: &Entry) -> Result<Vec<u8>> {
    let name = &e.name;
    ensure!(e.size <= LARGEST, "{name} in the ZIP is larger than 64 MB");
    ensure!(
        number(b, e.offset, 4)? == 0x0403_4b50,
        "The ZIP file is damaged. Download it again"
    );
    let start = e.offset + 30 + number(b, e.offset + 26, 2)? + number(b, e.offset + 28, 2)?;
    let packed = b
        .get(start..start + e.packed)
        .context("The ZIP file is cut off. Download it again")?;
    let data = match e.method {
        0 => packed.to_vec(),
        8 => miniz_oxide::inflate::decompress_to_vec_with_limit(packed, e.size)
            .ok()
            .with_context(|| format!("{name} in the ZIP is damaged. Download it again"))?,
        _ => anyhow::bail!(
            "{name} is packed in an unusual way. Unpack the ZIP first and choose the files"
        ),
    };
    ensure!(
        data.len() == e.size && crc32(&data) == e.crc,
        "{name} in the ZIP is damaged. Download it again"
    );
    Ok(data)
}
fn ending(name: &str) -> String {
    name.rsplit_once('.')
        .map(|p| p.1.to_ascii_lowercase())
        .unwrap_or_default()
}
fn is_zip(path: &str) -> bool {
    ending(path.trim().trim_matches('"')) == "zip"
}
/// The same request with every ZIP replaced by the files in it. `zip` gives all
/// kinds that have no file of their own, and a single field can name a ZIP too.
/// `zip_pick` says which one to take when a ZIP has several of a kind.
pub(super) fn open(v: &Value, dir: &Path) -> Result<(Value, Value)> {
    let (mut ask, mut choices) = (v.clone(), json!({}));
    let get = |key: &str| v[key].as_str().unwrap_or_default().trim();
    let all = get("zip");
    ensure!(
        all.is_empty() || is_zip(all),
        "Choose a ZIP file as the part site delivers it"
    );
    for (kind, endings) in KINDS {
        let own = get(kind);
        let source = if own.is_empty() { all } else { own };
        if source.is_empty() || !is_zip(source) {
            continue;
        }
        let path = file(source, "ZIP file", &["zip"], "")?;
        let bytes = fs::read(&path)?;
        let mut found: Vec<Entry> = entries(&bytes)?
            .into_iter()
            .filter(|e| endings.contains(&ending(&e.name).as_str()))
            .collect();
        // Several footprints are often one part with more or less solder around the
        // pads, such as X, X-L and X-M. The plain name is the usual one.
        found.sort_by_key(|e| {
            let rank = endings.iter().position(|x| *x == ending(&e.name));
            (
                rank,
                e.name.rsplit('/').next().unwrap_or("").len(),
                e.name.clone(),
            )
        });
        let Some(first) = found.first() else {
            if kind == "model" && own.is_empty() {
                continue;
            }
            anyhow::bail!(
                "This ZIP has no KiCad {kind}{}. Download the part again and choose KiCad as the format",
                if kind == "model" { "" } else { " file" }
            );
        };
        let wanted = v["zip_pick"][kind].as_str();
        let entry = found
            .iter()
            .find(|e| Some(e.name.as_str()) == wanted)
            .unwrap_or(first);
        let plain = entry.name.rsplit('/').next().unwrap_or_default();
        let to = dir.join("zip").join(kind);
        fs::create_dir_all(&to)?;
        let to = to.join(format!(
            "{}.{}",
            safe(plain.rsplit_once('.').map_or(plain, |p| p.0)),
            ending(plain)
        ));
        fs::write(&to, unpack(&bytes, entry)?)?;
        ask[kind] = json!(crate::active::plain(&to));
        choices[kind] =
            json!({"files":found.iter().map(|e| &e.name).collect::<Vec<_>>(),"picked":entry.name});
    }
    Ok((ask, choices))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    /// Our own writer makes flat names, so a folder is patched in with equal length.
    fn zip(names: &[(&str, &str)]) -> Vec<u8> {
        let files: BTreeMap<String, Vec<u8>> = names
            .iter()
            .map(|(n, d)| (n.replace('/', "~"), d.as_bytes().to_vec()))
            .collect();
        let made = crate::project::archive::zip(&files).unwrap();
        made.into_iter()
            .map(|b| if b == b'~' { b'/' } else { b })
            .collect()
    }
    #[test]
    fn takes_the_usual_files_and_never_leaves_the_folder() -> Result<()> {
        let t = tempfile::tempdir()?;
        let path = t.path().join("part.zip");
        fs::write(
            &path,
            zip(&[
                ("KiCad/A.lib", "old"),
                ("KiCad/A.kicad_sym", "new"),
                ("f.pretty/A-L.kicad_mod", "loose"),
                ("../../../A.kicad_mod", "nominal"),
                ("readme.txt", "x"),
            ]),
        )?;
        let ask = json!({"zip":path});
        let (v, c) = open(&ask, t.path())?;
        let read = |v: &Value, k: &str| fs::read_to_string(v[k].as_str().unwrap()).unwrap();
        assert_eq!(
            (read(&v, "symbol"), read(&v, "footprint")),
            ("new".into(), "nominal".into())
        );
        assert!(v["model"].is_null() && c["model"].is_null());
        assert!(Path::new(v["footprint"].as_str().unwrap()).ends_with("zip/footprint/A.kicad_mod"));
        assert_eq!(c["footprint"]["files"].as_array().unwrap().len(), 2);
        let ask = json!({"zip":path,"zip_pick":{"footprint":"f.pretty/A-L.kicad_mod"}});
        assert_eq!(read(&open(&ask, t.path())?.0, "footprint"), "loose");
        // A field of its own that names a ZIP must find its kind in it.
        let e = open(&json!({"model":path}), t.path())
            .unwrap_err()
            .to_string();
        assert!(e.contains("no KiCad model"), "{e}");
        Ok(())
    }
    #[test]
    fn refuses_damaged_files_without_a_crash() -> Result<()> {
        let t = tempfile::tempdir()?;
        let path = t.path().join("part.zip");
        let good = zip(&[("A.kicad_sym", "symbol text"), ("A.kicad_mod", "footprint")]);
        let ask = json!({"zip":path});
        for cut in 0..good.len() {
            fs::write(&path, &good[..cut])?;
            assert!(open(&ask, t.path()).is_err(), "{cut}");
        }
        for at in 0..good.len() {
            let mut bad = good.clone();
            bad[at] ^= 0xff;
            fs::write(&path, bad)?;
            let _ = open(&ask, t.path());
        }
        let text = good.windows(6).position(|w| w == b"symbol").unwrap();
        let mut bad = good;
        bad[text] = b'X';
        fs::write(&path, bad)?;
        assert!(
            open(&ask, t.path())
                .unwrap_err()
                .to_string()
                .contains("damaged")
        );
        Ok(())
    }
}
