use anyhow::{Context, Result};
use std::{env, fs, path::PathBuf};
fn main() -> Result<()> {
    let mut args = env::args().skip(1);
    let path = PathBuf::from(args.next().context("expected board path")?);
    let rules = serde_json::from_slice(&fs::read(path.with_extension("kicad_pro"))?)?;
    let design = circuitforge_core::board::specctra::design(
        &fs::read_to_string(path)?,
        &rules,
        args.next().map(|v| v.parse()).transpose()?,
    )?;
    print!("{}", design.dsn);
    Ok(())
}
