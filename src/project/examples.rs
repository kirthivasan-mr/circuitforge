//! Example projects installed with CircuitForge. They are opened as a copy, so the
//! installed ones never change.
use super::*;

#[derive(Deserialize, Serialize)]
pub struct Example {
    /// Its folder in samples/Examples, and the name of the copy.
    pub name: String,
    pub text: String,
}
/// The examples that are really there. An installation without them has none.
pub fn list(samples: &Path) -> Vec<Example> {
    let folder = samples.join("Examples");
    fs::read(folder.join("examples.json"))
        .ok()
        .and_then(|b| serde_json::from_slice::<Vec<Example>>(&b).ok())
        .unwrap_or_default()
        .into_iter()
        .filter(|e| folder.join(&e.name).is_dir())
        .collect()
}
/// Copy an example into `parent` under a name that is still free.
pub fn copy(samples: &Path, name: &str, parent: &Path) -> Result<Project> {
    ensure!(
        list(samples).iter().any(|e| e.name == name),
        "This example is not installed. Run the CircuitForge setup again"
    );
    fs::create_dir_all(parent)?;
    let parent = parent.canonicalize()?;
    let temp = tempfile::tempdir_in(&parent)?;
    tree(&samples.join("Examples").join(name), Some(temp.path()))?;
    // Refuses folders that must not hold a project, before anything is left there.
    Project::new(&temp.path().to_string_lossy())?.live()?;
    for n in 1..1000 {
        let out = parent.join(if n == 1 {
            name.to_owned()
        } else {
            format!("{name} {n}")
        });
        if out.try_exists()? {
            continue;
        }
        fs::rename(temp.path(), &out)?;
        return Project::new(&out.to_string_lossy())?.live();
    }
    anyhow::bail!("Too many copies of this example. Remove some of them first")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn copies_get_free_names_and_keep_the_original() -> Result<()> {
        let samples = Path::new("samples");
        let all = list(samples);
        assert!((3..=5).contains(&all.len()));
        let source = |e: &Example| samples.join("Examples").join(&e.name);
        for e in &all {
            assert!(!e.text.is_empty() && Project::new(&source(e).to_string_lossy()).is_ok());
        }
        let before = tree(&source(&all[0]), None)?;
        let t = tempfile::tempdir()?;
        let first = copy(samples, &all[0].name, t.path())?;
        let second = copy(samples, &all[0].name, t.path())?;
        assert_ne!(first.root, second.root);
        assert_eq!(tree(&first.root, None)?, before);
        fs::write(second.path(), "changed")?;
        assert_eq!(tree(&source(&all[0]), None)?, before);
        // Nothing but the two copies is left behind.
        assert_eq!(fs::read_dir(t.path())?.count(), 2);
        assert!(copy(samples, "../Divider", t.path()).is_err());
        Ok(())
    }
}
