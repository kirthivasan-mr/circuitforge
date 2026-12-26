use crate::project::{Move, Project};
use anyhow::{Context, Result, ensure};
use std::io::{self, Write};
fn ask(label: &str) -> Result<String> {
    print!("{label}  > ");
    io::stdout().flush()?;
    let mut s = String::new();
    io::stdin().read_line(&mut s)?;
    Ok(s.trim().trim_matches('"').to_string())
}
fn coordinate(label: &str) -> Result<i64> {
    let n = ask(label)?.parse::<f64>()? * 1e6;
    ensure!(
        n.is_finite() && n.abs() < 2.1e9 && (n - n.round()).abs() < 0.00001,
        "Expected mm, up to six decimal places"
    );
    Ok(n.round() as i64)
}
fn session(p: &Project) -> Result<()> {
    let board = p.inspect()?;
    let fps = board["footprints"].as_array().unwrap();
    println!(
        "\n  {}    |    {} footprints    {} tracks    {} vias",
        board["board"].as_str().unwrap(),
        fps.len(),
        board["tracks"],
        board["vias"]
    );
    println!(
        "  Saved project  /  revision {}\n",
        &board["revision"].as_str().unwrap()[..12]
    );
    println!(
        "  {:12} {:>10} {:>10}   {:8}   Library",
        "Reference", "X (mm)", "Y (mm)", "Side"
    );
    for x in fps.iter().take(20) {
        println!(
            "  {:12} {:10.3} {:10.3}   {:8}   {}",
            x["ref"].as_str().unwrap_or("?"),
            x["xy_nm"][0].as_f64().unwrap() / 1e6,
            x["xy_nm"][1].as_f64().unwrap() / 1e6,
            x["layer"].as_str().unwrap(),
            x["library"].as_str().unwrap()
        );
    }
    if fps.len() > 20 {
        println!("  Showing 20 of {}. Enter any exact reference.", fps.len())
    }
    loop {
        let name = ask("\n  Select a footprint or press Enter to leave")?;
        if name.is_empty() {
            break;
        }
        let hits: Vec<_> = fps
            .iter()
            .filter(|x| {
                x["ref"]
                    .as_str()
                    .is_some_and(|r| r.eq_ignore_ascii_case(&name))
            })
            .collect();
        if hits.len() != 1 {
            println!("  Expected a unique reference.");
            continue;
        }
        let x = hits[0];
        println!(
            "  {}   {}   {} pads",
            name,
            x["id"],
            x["pads"].as_array().unwrap().len()
        );
        for pad in x["pads"].as_array().unwrap() {
            println!(
                "  Pad {}   {}",
                pad["number"],
                pad["net"].as_str().unwrap_or("No net")
            )
        }
        if ask("  Type M to preview a move, or Enter to go back")?.eq_ignore_ascii_case("m") {
            let x_nm = coordinate("  New X in mm")?;
            let y_nm = coordinate("  New Y in mm")?;
            println!("  Running KiCad DRC on the saved board and proposed copy...");
            let result = p.preview(Move {
                revision: board["revision"].as_str().unwrap().into(),
                id: x["id"].as_str().context("no UUID")?.into(),
                x_nm,
                y_nm,
                turns: 0,
                flip: false,
                tracks: Default::default(),
            })?;
            let v = &result["validation"];
            println!(
                "  {} baseline errors, {} unchanged, {} warnings or exclusions on candidate.",
                v["baseline_errors"], v["unchanged_errors"], v["candidate_warnings_or_exclusions"]
            );
            let tx = result["transaction"].as_str().unwrap();
            let digest = result["digest"].as_str().unwrap();
            if v["allowed"] == false {
                println!("  BLOCKED   New or uncertain errors");
                for e in v["new_or_uncertain"].as_array().unwrap().iter().take(8) {
                    println!("  {}  {}", e["type"], e["description"])
                }
                p.transaction(tx, "abort", digest)?;
            } else if ask("  No new errors detected. Type SAVE to export a separate project")?
                == "SAVE"
            {
                let out = p.transaction(tx, "commit", digest)?;
                println!(
                    "  Exported to {}\n  Transaction {}\n  Digest {}",
                    out["output"].as_str().unwrap(),
                    tx,
                    digest
                );
            } else {
                p.transaction(tx, "abort", digest)?;
                println!("  Preview cancelled.")
            }
        }
    }
    Ok(())
}
pub fn run() -> Result<()> {
    println!(
        "\n  CIRCUITFORGE     /     PCB workspace     /     0.1.0\n  ----------------------------------------------------\n  Work on saved KiCad boards. Exports are separate copies.\n  Try TP3 on the sample at X 30, Y 28 mm.\n"
    );
    let path = ask("  Drop a .kicad_pcb file here or press Enter for Probe")?;
    let demo = std::env::current_exe()?
        .parent()
        .unwrap()
        .join("samples/Probe/Probe.kicad_pcb");
    let p = Project::new(if path.is_empty() {
        demo.to_str().context("sample path")?
    } else {
        &path
    })?;
    session(&p)
}
