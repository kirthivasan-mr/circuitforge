//! Generate local production files from a committed, unchanged project.
//! Normal edit comparison permits existing errors. This gate does not.
use super::*;
use std::collections::BTreeMap;

fn clean(report: &Value) -> Result<Value> {
    let evidence = policy::compare(report, report)?;
    let ignored = report["ignored_checks"]
        .as_array()
        .context("missing DRC coverage")?;
    ensure!(
        !ignored
            .iter()
            .any(|v| matches!(v["key"].as_str(), None | Some("unconnected_items"))),
        "unconnected checks disabled or unknown"
    );
    ensure!(
        evidence["unrouted"] == 0 && evidence["baseline_errors"] == 0,
        "Manufacturing blocked by {} DRC errors and {} unrouted connections",
        evidence["baseline_errors"],
        evidence["unrouted"]
    );
    Ok(evidence)
}

impl Project {
    fn committed(&self, revision: &str) -> Result<String> {
        let folder = self
            .root
            .file_name()
            .and_then(|n| n.to_str())
            .context("project folder")?;
        let head;
        let (parent, prefix) = if self.is_live() {
            head =
                fs::read_to_string(self.store.join("head")).context("Commit this project first")?;
            ensure!(head.len() == 64, "missing checked commit");
            (folder, head.as_str())
        } else {
            folder
                .rsplit_once(".cf-export-")
                .context("Open a checked project export first")?
        };
        ensure!(
            prefix.len() == if self.is_live() { 64 } else { 16 }
                && prefix.bytes().all(|v| v.is_ascii_hexdigit()),
            "expected a committed export"
        );
        let mut transactions = vec![];
        for entry in fs::read_dir(&self.store)? {
            let entry = entry?;
            let tx = entry.file_name().to_string_lossy().into_owned();
            if tx.len() == 64 && tx.starts_with(prefix) && tx.bytes().all(|v| v.is_ascii_hexdigit())
            {
                transactions.push(tx);
            }
        }
        ensure!(
            transactions.len() == 1,
            "missing or ambiguous commit receipt"
        );
        let tx = transactions.pop().unwrap();
        let dir = self.store.join(&tx);
        let bytes = fs::read(dir.join("ticket.json"))?;
        ensure!(
            hash(&bytes) == tx
                && fs::read_to_string(dir.join("commit"))? == tx
                && !dir.join("aborted").try_exists()?,
            "invalid commit receipt"
        );
        let ticket: Value = serde_json::from_slice(&bytes)?;
        ensure!(
            (ticket["project"] == json!(self.root.parent().unwrap().join(parent))
                || ticket["project"]
                    .as_str()
                    .map(Path::new)
                    .is_some_and(|p| p.file_name().is_some()
                        && Self::export_path(p, &tx, false) == self.root))
                && ticket["board"] == self.name
                && ticket["validation"]["allowed"] == true
                && ticket["digest"] == revision,
            "export does not match checked digest"
        );
        let v = &ticket["validation"];
        ensure!(
            v["unrouted"] == 0 && v["unchanged_errors"] == 0 && v["new_or_uncertain"] == json!([]),
            "checked export has DRC errors, unrouted connections or incomplete evidence"
        );
        Ok(tx)
    }

    pub fn manufacture(&self, revision: &str) -> Result<Value> {
        let _guard = self.lock()?;
        let tx = self.committed(revision)?;
        let t = tempfile::tempdir_in(&self.store)?;
        let dir = t.path();
        let base = dir.join("base");
        fs::create_dir(&base)?;
        ensure!(
            tree(&self.root, Some(&base))? == revision && tree(&base, None)? == revision,
            "stale export"
        );
        let pcb = base.join(&self.name);
        let sch = pcb.with_extension("kicad_sch");
        ensure!(
            sch.is_file() && pcb.with_extension("kicad_pro").is_file(),
            "matching schematic and project required"
        );
        let board = board::inspect(&fs::read_to_string(&pcb)?)?;
        ensure!(
            board["footprints"]
                .as_array()
                .is_some_and(|a| !a.is_empty()),
            "create and route the PCB first"
        );
        let drc = check_board(&pcb, &dir.join("drc.json"), true)?;
        let mut validation = clean(&drc)?;
        let mut text = fs::read_to_string(&pcb)?;
        let zones = board["zones"].as_u64().unwrap_or(0) > 0;
        if zones {
            let review = dir.join("review");
            fs::create_dir(&review)?;
            tree(&base, Some(&review))?;
            self.refill(dir, &review)?;
            text = fs::read_to_string(review.join(&self.name))?;
        }
        let settings: Value = serde_json::from_slice(&fs::read(pcb.with_extension("kicad_pro"))?)?;
        quality::review(&text, &mut validation, None, &drc, &settings, &board, zones)?;
        quality::review_loads(&text, &mut validation, &self.loads())?;
        ensure!(
            validation["allowed"] == true && validation["manufacturing_issues"] == json!([]),
            "Manufacturing blocked. Review quality findings {}, DRC {} and zones {}",
            validation["manufacturing_issues"],
            validation["blocking_findings"],
            validation["zones"]["warnings"]
        );

        let out = dir.join("erc.json");
        kicad(
            &sch,
            &out,
            &["sch", "erc", "--format", "json", "--severity-all"],
        )?;
        let erc: Value = serde_json::from_slice(&fs::read(&out)?)?;
        ensure!(
            erc["source"] == json!(sch.file_name().unwrap().to_str())
                && erc["kicad_version"] == drc["kicad_version"],
            "invalid ERC context"
        );
        validation["erc"] = policy::compare_erc(&erc, &erc)?;
        ensure!(
            validation["erc"]["baseline_errors"] == 0,
            "Manufacturing blocked by ERC errors"
        );
        validation["polarity"] = json!(polarity(&sch)?);
        let mut layers = board["layers"]
            .as_array()
            .context("no layers")?
            .iter()
            .filter_map(Value::as_str)
            .filter(|l| l.ends_with(".Cu"))
            .collect::<Vec<_>>();
        ensure!(
            layers.contains(&"F.Cu") && layers.contains(&"B.Cu"),
            "unsupported stackup"
        );
        layers.extend([
            "F.Mask",
            "B.Mask",
            "F.Silkscreen",
            "B.Silkscreen",
            "F.Paste",
            "B.Paste",
            "Edge.Cuts",
        ]);
        let plots = dir.join("plots");
        fs::create_dir(&plots)?;
        kicad(
            &pcb,
            &plots,
            &[
                "pcb",
                "export",
                "gerbers",
                "--check-zones",
                "--no-protel-ext",
                "--layers",
                &layers.join(","),
            ],
        )?;
        kicad(
            &pcb,
            &plots,
            &[
                "pcb",
                "export",
                "drill",
                "--format",
                "excellon",
                "--excellon-separate-th",
            ],
        )?;
        let mut files = BTreeMap::new();
        for entry in fs::read_dir(&plots)? {
            let e = entry?;
            ensure!(e.file_type()?.is_file(), "unexpected plot output");
            let file = e
                .file_name()
                .into_string()
                .map_err(|_| anyhow::anyhow!("invalid plot filename"))?;
            let bytes = fs::read(e.path())?;
            ensure!(!bytes.is_empty(), "empty plot");
            files.insert(file, bytes);
        }
        let stem = pcb
            .file_stem()
            .unwrap()
            .to_str()
            .context("invalid board name")?;
        if !validation["fab_profile"].is_null() {
            let job = files
                .get_mut(&format!("{stem}-job.gbrjob"))
                .context("missing Gerber job for fabrication profile")?;
            *job = quality::job(job, &validation["fab_profile"])?;
        }
        for layer in &layers {
            let file = format!("{stem}-{}.gbr", layer.replace('.', "_"));
            ensure!(
                files
                    .get(&file)
                    .is_some_and(|data| data.starts_with(b"%") || data.starts_with(b"G04")),
                "missing or invalid Gerber {file}"
            );
        }
        for side in ["PTH", "NPTH"] {
            let name = format!("{stem}-{side}.drl");
            ensure!(
                files.get(&name).is_some_and(|v| v.starts_with(b"M48")),
                "missing drill output {name}"
            );
        }
        for (name, input, args) in [
            (
                "BOM.csv",
                &sch,
                &[
                    "sch",
                    "export",
                    "bom",
                    "--exclude-dnp",
                    "--fields",
                    "Reference,Value,Footprint,QUANTITY,DNP,Voltage,Tolerance,Dielectric,Power,Current,Temperature,Manufacturer,MPN,Datasheet",
                    "--labels",
                    "Refs,Value,Footprint,Qty,DNP,Voltage,Tolerance,Dielectric,Power,Current,Temperature,Manufacturer,MPN,Datasheet",
                ][..],
            ),
            (
                "Positions.csv",
                &pcb,
                &[
                    "pcb",
                    "export",
                    "pos",
                    "--format",
                    "csv",
                    "--units",
                    "mm",
                    "--side",
                    "both",
                    "--exclude-dnp",
                ][..],
            ),
        ] {
            let output = dir.join(name);
            kicad(input, &output, args)?;
            let csv = fs::read_to_string(output)?;
            ensure!(
                csv.lines().nth(1).is_some_and(|l| !l.trim().is_empty()),
                "no entries in {name}"
            );
            if name == "BOM.csv" {
                validation["bom_warnings"] = json!(quality::bom_warnings(&csv)?);
            }
            files.insert(name.into(), csv.into_bytes());
        }
        for report in ["drc.json", "erc.json"] {
            files.insert(report.into(), fs::read(dir.join(report))?);
        }
        let metadata = json!({"revision":revision,"transaction":tx,"board":self.name,"validation":validation,
            "note":quality::NOTICE});
        files.insert("Review.json".into(), serde_json::to_vec_pretty(&metadata)?);
        let bytes = archive::zip(&files)?;
        let digest = hash(&bytes);
        let mut staged = tempfile::NamedTempFile::new_in(&self.store)?;
        staged.write_all(&bytes)?;
        staged.as_file().sync_all()?;
        ensure!(
            tree(&base, None)? == revision
                && tree(&self.root, None)? == revision
                && self.committed(revision)? == tx,
            "export changed during generation"
        );
        let path = self.root.parent().unwrap().join(format!(
            "{stem}-manufacturing-{}-{}.zip",
            &tx[..16],
            &digest[..12]
        ));
        staged
            .persist_noclobber(&path)
            .context("cannot publish a new manufacturing ZIP")?;
        Ok(
            json!({"output":path,"sha256":digest,"files":files.keys().collect::<Vec<_>>(),"revision":revision,"transaction":tx,"validation":validation}),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_existing_errors_even_when_edit_comparison_passes() {
        let mut v = json!({"$schema":"https://schemas.kicad.org/drc.v1.json","kicad_version":"10.0.8","source":"B.kicad_pcb",
            "included_severities":["error","warning","exclusion"],"coordinate_units":"mm","ignored_checks":[],
            "violations":[],"unconnected_items":[],"schematic_parity":[]});
        assert!(clean(&v).is_ok());
        for (list, severity) in [
            ("violations", "error"),
            ("unconnected_items", "warning"),
            ("schematic_parity", "error"),
        ] {
            v[list] = json!([{"severity":severity,"type":"test","items":[]}]);
            assert_eq!(policy::compare(&v, &v).unwrap()["allowed"], true);
            assert!(clean(&v).is_err());
            v[list] = json!([]);
        }
        v["ignored_checks"] = json!([{"key":"unconnected_items"}]);
        assert!(clean(&v).is_err());
    }
}
