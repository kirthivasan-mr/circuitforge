use anyhow::{Context, Result};
use std::{env, fs, path::PathBuf, time::Duration};
fn main() -> Result<()> {
    let mut args = env::args().skip(1);
    let path = PathBuf::from(args.next().context("expected board path")?);
    let settings = serde_json::from_slice(&fs::read(path.with_extension("kicad_pro"))?)?;
    let passes = args.next().unwrap_or("5".into()).parse()?;
    let rules = match args.next() {
        Some(file) if file != "-" => serde_json::from_slice(&fs::read(file)?)?,
        _ => Default::default(),
    };
    // Optional copper layer count expands an implicit two-layer stack in memory.
    let mut board = fs::read_to_string(&path)?;
    if let Some(count) = args.next() {
        board = circuitforge_core::board::router::expand_stack(&board, count.parse()?)?;
    }
    let (_, report) = circuitforge_core::board::router::constrained(
        &board,
        &settings,
        None,
        passes,
        Duration::from_secs(120),
        &rules,
    )?;
    println!("{report}");
    Ok(())
}
