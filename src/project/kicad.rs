//! Running KiCad's command line: time limit, progress, cancelling and the
//! design rule check with its stored reports.
use super::*;
use std::sync::Mutex;

pub fn cli() -> PathBuf {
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
pub(super) fn kicad(input: &Path, out: &Path, args: &[&str]) -> Result<()> {
    run_kicad(input, Some(out), args, None)
}
pub(super) const CANCELLED: &str = "Cancelled. Nothing was changed.";
/// Running KiCad processes, oldest first. A check can use two at once.
static STEPS: Mutex<Vec<(&'static str, Instant)>> = Mutex::new(vec![]);
/// Called before a check that the user can cancel.
pub fn begin() {
    board::router::stop(false);
}
pub fn cancel() {
    board::router::stop(true);
}
/// What KiCad or the autorouter is doing now, for a progress line. Only the
/// autorouter has a `total`.
pub fn progress() -> Value {
    let now = STEPS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .first()
        .copied();
    if let (None, Some(p)) = (now, board::router::progress()) {
        return json!({"step":p.step,"seconds":p.begin.elapsed().as_secs(),"limit":p.limit.as_secs(),"open":p.open,"total":p.total});
    }
    json!({"step":now.map(|s| s.0),"seconds":now.map(|s| s.1.elapsed().as_secs()),"limit":time_limit().as_secs()})
}
/// Large boards can need minutes. CIRCUITFORGE_KICAD_TIMEOUT_S changes the limit.
fn time_limit() -> Duration {
    let set = std::env::var("CIRCUITFORGE_KICAD_TIMEOUT_S")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok());
    Duration::from_secs(set.unwrap_or(600).clamp(5, 7200))
}
fn describe(args: &[&str]) -> &'static str {
    if args.contains(&"--save-board") {
        "Filling zones"
    } else if args.contains(&"drc") {
        "Checking the board"
    } else if args.contains(&"erc") {
        "Checking the schematic"
    } else if args.contains(&"netlist") {
        "Reading the nets"
    } else {
        "Creating files"
    }
}
pub(super) fn run_kicad(
    input: &Path,
    out: Option<&Path>,
    args: &[&str],
    log: Option<&Path>,
) -> Result<()> {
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
    // Logged runs are 3D exports, which block nothing and are not cancelled.
    let shown = log.is_none();
    let limit = time_limit();
    let t = Instant::now();
    if shown {
        STEPS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push((describe(args), t));
    }
    let stop = |child: &mut std::process::Child, why: String| -> Result<()> {
        let _ = child.kill();
        let _ = child.wait();
        anyhow::bail!(why)
    };
    let result = loop {
        match child.try_wait() {
            Ok(Some(code)) if code.success() => break Ok(()),
            Ok(Some(code)) => break Err(anyhow::anyhow!("KiCad check failed {code}")),
            Ok(None) => (),
            Err(e) => break Err(e.into()),
        }
        if shown && board::router::stopped() {
            break stop(&mut child, CANCELLED.into());
        }
        if t.elapsed() > limit {
            break stop(
                &mut child,
                format!(
                    "KiCad needed more than {} s ({}) and was stopped. Set CIRCUITFORGE_KICAD_TIMEOUT_S to allow more seconds",
                    limit.as_secs(),
                    describe(args).to_lowercase()
                ),
            );
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    if shown {
        STEPS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|s| s.1 != t);
    }
    result
}
/// KiCad 10.0 from 10.0.8 on. Older ones write reports without the checks used here.
pub(super) fn supported(version: &Value) -> bool {
    patch(version).is_some_and(|n| n >= 8)
}
fn patch(version: &Value) -> Option<u32> {
    version.as_str()?.strip_prefix("10.0.")?.parse().ok()
}
/// A notice for releases that came out after the last tested one, 10.0.9.
pub(super) fn newer_kicad(version: &Value) -> Option<String> {
    patch(version).filter(|n| *n > 9).map(|n| {
        format!("KiCad 10.0.{n} is newer than the versions CircuitForge was tested with (10.0.8 and 10.0.9). Compare the result in KiCad itself.")
    })
}
/// `check_board` with a stored report for a folder that was checked before. The
/// key covers every file, the options and the KiCad program.
pub(super) fn check_stored(store: &Path, input: &Path, out: &Path, parity: bool) -> Result<Value> {
    const KEEP: usize = 12;
    let folder = input.parent().context("board folder")?;
    let dir = store.join("drc-reports");
    let program = fs::metadata(cli()).map_or(String::new(), |m| {
        format!("{} {:?}", m.len(), m.modified().ok())
    });
    let file = dir.join(format!(
        "{}.json",
        &hash(format!(
            "1\n{}\n{:?}\n{parity}\n{program}",
            tree(folder, None)?,
            input.file_name()
        ))[..40]
    ));
    let recent = |m: fs::Metadata| {
        m.modified()
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age < Duration::from_secs(24 * 3600))
    };
    if fs::metadata(&file).is_ok_and(recent)
        && let Ok(bytes) = fs::read(&file)
        && let Ok(report) = serde_json::from_slice(&bytes)
    {
        fs::write(out, bytes)?;
        return Ok(report);
    }
    let report = check_board(input, out, parity)?;
    // Best effort: without a stored report the next check only takes longer.
    let _ = (|| -> Result<()> {
        fs::create_dir_all(&dir)?;
        crate::active::atomic(&file, &fs::read(out)?)?;
        let mut all: Vec<_> = fs::read_dir(&dir)?
            .filter_map(|e| {
                let e = e.ok()?;
                Some((e.metadata().ok()?.modified().ok()?, e.path()))
            })
            .collect();
        all.sort();
        for (_, old) in all.iter().rev().skip(KEEP) {
            fs::remove_file(old)?;
        }
        Ok(())
    })();
    Ok(report)
}
pub(super) fn check_board(input: &Path, out: &Path, parity: bool) -> Result<Value> {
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
        supported(&v["kicad_version"]),
        "KiCad {} is not supported. Install KiCad 10.0.8 or a later 10.0 version",
        v["kicad_version"]
    );
    ensure!(
        v["source"].as_str() == input.file_name().and_then(|n| n.to_str()),
        "unexpected KiCad report source"
    );
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn later_10_0_releases_pass_with_a_notice() {
        for (v, ok, notice) in [
            ("10.0.7", false, false),
            ("10.0.8", true, false),
            ("10.0.9", true, false),
            ("10.0.10", true, true),
            ("10.1.0", false, false),
            ("11.0.8", false, false),
        ] {
            assert_eq!(supported(&json!(v)), ok, "{v}");
            assert_eq!(newer_kicad(&json!(v)).is_some(), notice, "{v}");
        }
    }
}
