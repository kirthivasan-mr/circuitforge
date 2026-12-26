use super::*;
use crate::active::atomic;

fn writable(path: &Path) -> Result<()> {
    let exe = std::env::current_exe()?.canonicalize()?;
    ensure!(
        !path.starts_with(exe.parent().unwrap())
            && !path.components().any(|x| ["samples", ".circuitforge"]
                .iter()
                .any(|s| x.as_os_str().eq_ignore_ascii_case(s))),
        "Choose a project folder outside the installation, samples and history"
    );
    Ok(())
}

impl Project {
    pub fn live(mut self) -> Result<Self> {
        writable(&self.root)?;
        self.store = self.root.join(".circuitforge");
        if self.store.try_exists()? {
            ensure!(
                self.store.canonicalize()? == self.store,
                "invalid history folder"
            )
        }
        Ok(self)
    }
    pub fn is_live(&self) -> bool {
        self.store.parent() == Some(&self.root)
    }
    pub fn create(template: &Path, name: &str, parent: &Path) -> Result<Self> {
        ensure!(
            !name.is_empty()
                && name.len() <= 96
                && name == name.trim()
                && !name.ends_with('.')
                && name
                    .chars()
                    .all(|c| c.is_alphanumeric() || " -_.".contains(c)),
            "Use a project name with letters, numbers, spaces, dots, hyphens or underscores"
        );
        ensure!(parent.is_absolute(), "Choose an absolute parent folder");
        writable(parent)?;
        let existing = parent
            .ancestors()
            .find(|p| p.exists())
            .context("parent folder")?;
        writable(&existing.canonicalize()?)?;
        fs::create_dir_all(parent)?;
        let parent = parent.canonicalize()?;
        writable(&parent)?;
        let out = parent.join(name);
        writable(&out)?;
        ensure!(!out.try_exists()?, "Project folder already exists");
        let temp = tempfile::tempdir_in(&parent)?;
        let dir = temp.path();
        for file in ["sym-lib-table", "fp-lib-table", "CircuitForge.kicad_sym"] {
            fs::copy(template.join(file), dir.join(file))?;
        }
        let pretty = dir.join("CircuitForge.pretty");
        fs::create_dir(&pretty)?;
        tree(&template.join("CircuitForge.pretty"), Some(&pretty))?;
        for (ext, id, anchor) in [
            (
                "pcb",
                "ab215da6-12ed-415b-b301-92e73bf37091",
                r#"(paper "A4")"#,
            ),
            (
                "sch",
                "61774afe-f6bb-42b5-9024-7bef697ccb01",
                r#"(paper "A4")"#,
            ),
        ] {
            let text = fs::read_to_string(template.join(format!("Blank.kicad_{ext}")))?;
            ensure!(
                text.contains(id) && text.contains(anchor),
                "unexpected Blank template"
            );
            let mut text = text.replace(id, &uuid()?);
            if ext == "pcb" {
                text = board::start_centred(&text)?;
            }
            let title = format!(r#" (title_block (title "{name}"))"#);
            let paper = text.find("(paper ").context("paper size")?;
            let end = paper + text[paper..].find(')').context("paper size")? + 1;
            text.insert_str(end, &title);
            fs::write(dir.join(format!("{name}.kicad_{ext}")), text)?;
        }
        let mut settings: Value =
            serde_json::from_slice(&fs::read(template.join("Blank.kicad_pro"))?)?;
        settings["meta"]["filename"] = json!(format!("{name}.kicad_pro"));
        fs::write(
            dir.join(format!("{name}.kicad_pro")),
            serde_json::to_vec_pretty(&settings)?,
        )?;
        fs::create_dir(dir.join(".circuitforge"))?;
        Self::publish_folder(dir, &out)
    }
    fn publish_folder(dir: &Path, out: &Path) -> Result<Self> {
        #[cfg(target_os = "linux")]
        rustix::fs::renameat_with(
            rustix::fs::CWD,
            dir,
            rustix::fs::CWD,
            out,
            rustix::fs::RenameFlags::NOREPLACE,
        )?;
        #[cfg(not(target_os = "linux"))]
        fs::rename(dir, out)?;
        Self::new(&out.to_string_lossy())?.live()
    }
    /// Only upgrade a private copy. Never let KiCad follow external subsheets.
    pub fn upgrade_copy(&self, revision: &str) -> Result<Self> {
        let _lock = self.lock()?;
        let parent = self.root.parent().context("project parent")?;
        let out = parent.join(format!(
            "{}-KiCad10",
            self.root.file_name().unwrap().to_string_lossy()
        ));
        writable(&out)?;
        ensure!(
            !out.try_exists()?,
            "KiCad 10 copy already exists: {}",
            out.display()
        );
        let temp = tempfile::tempdir_in(parent)?;
        let dir = temp.path();
        let before = dir.join("base");
        let after = dir.join("candidate");
        fs::create_dir(&before)?;
        fs::create_dir(&after)?;
        ensure!(
            tree(&self.root, Some(&before))? == revision
                && tree(&before, Some(&after))? == revision,
            CHANGED
        );
        let pcb = after.join(&self.name);
        let sch = pcb.with_extension("kicad_sch");
        let original =
            board::symbols(&fs::read_to_string(&sch).context("matching schematic required")?)?;
        ensure!(
            original["sheets"] == 0,
            "Use KiCad to upgrade hierarchical projects"
        );
        ensure!(
            pcb.with_extension("kicad_pro").is_file(),
            "project file required"
        );
        for (file, kind) in [(&sch, "sch"), (&pcb, "pcb")] {
            run_kicad(file, None, &[kind, "upgrade", "--force"], None)?;
        }
        let modern = board::inspect(&fs::read_to_string(&pcb)?)?;
        let sheet = board::schematic::scene(&fs::read_to_string(&sch)?)?;
        ensure!(
            modern["version"] == "20260206" && sheet["version"] == "20260306",
            "expected KiCad 10.0 output"
        );
        let check = self.check(dir, true, false)?;
        ensure!(
            check["allowed"] == true,
            "KiCad detected changed board errors or parity differences"
        );
        let erc = |folder: &Path, name: &str| -> Result<Value> {
            let report = dir.join(name);
            kicad(
                &folder.join(&self.name).with_extension("kicad_sch"),
                &report,
                &["sch", "erc", "--format", "json", "--severity-all"],
            )?;
            Ok(serde_json::from_slice(&fs::read(report)?)?)
        };
        let electrical = policy::compare_erc(
            &erc(&before, "old-erc.json")?,
            &erc(&after, "new-erc.json")?,
        )?;
        ensure!(
            electrical["allowed"] == true,
            "KiCad detected changed schematic errors"
        );
        ensure!(
            tree(&self.root, None)? == revision && tree(&before, None)? == revision,
            CHANGED
        );
        fs::create_dir(after.join(".circuitforge"))?;
        Self::publish_folder(&after, &out)
    }
    pub(super) fn live_transaction(
        &self,
        dir: &Path,
        tx: &str,
        action: &str,
        digest: &str,
        ticket: &Value,
    ) -> Result<Value> {
        let aborted = dir.join("aborted");
        let committed = dir.join("commit").exists();
        let base = dir.join("base");
        let candidate = dir.join("candidate");
        let revision = tree(&self.root, None)?;
        match action {
            "status" | "validate" => {
                if action == "validate" {
                    ensure!(
                        !aborted.exists()
                            && tree(&candidate, None)? == ticket["digest"]
                            && revision == ticket["revision"],
                        "This draft is out of date. Run the checks again"
                    );
                }
                return Ok(
                    json!({"preview":ticket,"aborted":aborted.exists(),"export_exists":committed,"undone":dir.join("undo").exists()}),
                );
            }
            "abort" => {
                ensure!(
                    !committed && !dir.join("commit.intent").exists(),
                    "This draft is already saved"
                );
                fs::write(aborted, b"aborted")?;
                return Ok(json!({"aborted":true}));
            }
            "undo" => ensure!(
                committed,
                "This draft was never saved, so there is nothing to undo"
            ),
            "commit" => ensure!(
                !dir.join("undo").exists(),
                "This change was undone. Make a new draft"
            ),
            _ => anyhow::bail!("unknown action"),
        }
        ensure!(
            !aborted.exists() && ticket["digest"] == digest,
            "This draft was dropped or replaced. Run the checks again"
        );
        ensure!(savable(&ticket["validation"]), NOT_SAVED);
        let undo = action == "undo";
        let (from, to, old, new) = if undo {
            (&candidate, &base, &ticket["digest"], &ticket["revision"])
        } else {
            (&base, &candidate, &ticket["revision"], &ticket["digest"])
        };
        let mark = dir.join(action);
        let intent = dir.join(format!("{action}.intent"));
        let replay = mark.exists();
        ensure!(
            tree(from, None)? == *old && tree(to, None)? == *new,
            "The checked draft was changed on disk. Run the checks again"
        );
        if replay || (intent.exists() && revision == *new) {
            ensure!(revision == *new, CHANGED);
        } else {
            // A crash between files leaves some old and some new. The intent names
            // this transaction, so retrying finishes it instead of staying stuck.
            let resume = intent.exists();
            ensure!(resume || revision == *old, CHANGED);
            // Drafts edit existing top-level KiCad files only. Leave other files untouched.
            let mut changes = vec![];
            for entry in fs::read_dir(to)? {
                let entry = entry?;
                if !entry.file_type()?.is_file() {
                    continue;
                }
                let name = entry.file_name();
                // KiCad may leave local settings beside a staged board.
                if ignored(&name.to_string_lossy()) {
                    continue;
                }
                let before = fs::read(from.join(&name))?;
                let after = fs::read(entry.path())?;
                if before != after {
                    ensure!(
                        matches!(
                            entry.path().extension().and_then(|s| s.to_str()),
                            Some("kicad_pcb" | "kicad_sch" | "kicad_pro")
                        ),
                        "unexpected draft file"
                    );
                    changes.push((self.root.join(name), before, after));
                }
            }
            // Refuse outside edits before writing anything.
            for (path, before, after) in &changes {
                let now = fs::read(path)?;
                ensure!(now == *before || (resume && now == *after), CHANGED);
            }
            fs::write(&intent, tx)?;
            let mut done = vec![];
            let result = (|| -> Result<()> {
                for change in &changes {
                    let (path, before, after) = change;
                    let now = fs::read(path)?;
                    if resume && now == *after {
                        continue;
                    }
                    ensure!(now == *before, CHANGED);
                    atomic(path, after)?;
                    done.push(change);
                }
                ensure!(
                    tree(&self.root, None)? == *new,
                    "The saved files could not be confirmed, so the old files were put back. Close other programs that use this project and try again"
                );
                Ok(())
            })();
            if let Err(e) = result {
                for (path, before, after) in done.into_iter().rev() {
                    if fs::read(path)? == *after {
                        atomic(path, before)?;
                    }
                }
                return Err(e);
            }
        }
        fs::write(mark, tx)?;
        if !replay {
            atomic(
                &self.store.join("head"),
                if undo { b"" } else { tx.as_bytes() },
            )?;
        }
        Ok(
            json!({"output":self.root,"receipt":{"parent":self.root,"transaction":tx,"digest":new},"published":true,"in_place":true,"replayed":replay,"restored_checkpoint":undo}),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn interrupted_commit_resumes_but_outside_edits_are_kept() -> Result<()> {
        let t = tempfile::tempdir()?;
        let root = t.path().join("Demo");
        fs::create_dir(&root)?;
        let (pcb, sch) = (root.join("Demo.kicad_pcb"), root.join("Demo.kicad_sch"));
        fs::write(&pcb, "old pcb")?;
        fs::write(&sch, "old sch")?;
        let p = Project::new(pcb.to_str().unwrap())?.live()?;
        let dir = p.store.join("tx");
        for side in ["base", "candidate"] {
            fs::create_dir_all(dir.join(side))?;
            tree(&root, Some(&dir.join(side)))?;
        }
        fs::write(dir.join("candidate/Demo.kicad_pcb"), "new pcb")?;
        fs::write(dir.join("candidate/Demo.kicad_sch"), "new sch")?;
        fs::write(dir.join("candidate/Demo.kicad_prl"), "{}")?;
        let digest = tree(&dir.join("candidate"), None)?;
        let ticket = json!({"revision":tree(&dir.join("base"), None)?,"digest":digest,"validation":{"allowed":true}});
        let run = |action: &str| p.live_transaction(&dir, "tx", action, &digest, &ticket);

        // Half written with no record of this commit: refuse.
        fs::write(&pcb, "new pcb")?;
        assert!(run("commit").is_err());
        // The same state after this commit began, plus someone else's edit: refuse, keep both.
        fs::write(dir.join("commit.intent"), "tx")?;
        fs::write(&sch, "my edit")?;
        assert!(run("commit").is_err());
        assert_eq!(fs::read_to_string(&sch)?, "my edit");
        assert_eq!(fs::read_to_string(&pcb)?, "new pcb");
        // A plain interruption: finish, then undo normally.
        fs::write(&sch, "old sch")?;
        assert_eq!(run("commit")?["published"], true);
        assert_eq!(tree(&root, None)?, digest);
        assert!(!root.join("Demo.kicad_prl").exists());
        assert_eq!(run("undo")?["restored_checkpoint"], true);
        assert_eq!(fs::read_to_string(&pcb)?, "old pcb");
        Ok(())
    }
}
