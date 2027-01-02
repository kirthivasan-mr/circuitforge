// A Windows GUI program, so opening the workspace never shows a console.
// Command-line modes attach to the calling terminal (or use inherited pipes).
#![cfg_attr(windows, windows_subsystem = "windows")]
mod active;
mod agents;
mod api;
mod chat;
mod console;
mod diagram;
#[cfg(windows)]
mod dialog;
#[cfg(windows)]
mod native;
mod project;
mod update;
mod workspace;
use anyhow::Result;
use serde_json::json;
fn run() -> Result<()> {
    let args = std::env::args().collect::<Vec<_>>();
    if args.len() == 1
        || args[1] == "--gui"
        || args[1] == "--serve"
        || (args.len() == 2
            && (args[1].ends_with(".kicad_pcb")
                || args[1].ends_with(".kicad_pro")
                || args[1].ends_with(".kicad_sch")))
    {
        if args.get(1).is_some_and(|a| a == "--serve") {
            attach_console(false);
        }
        return workspace::start(&args);
    }
    if args[1] == "--configure-mcp" {
        // One exit code for setup, which calls this once per agent.
        let ids: Vec<&str> = args[2..].iter().map(String::as_str).collect();
        anyhow::ensure!(!ids.is_empty(), "expected agent names");
        for r in agents::connect(&ids)?.as_array().into_iter().flatten() {
            if let Some(e) = r["error"].as_str() {
                anyhow::bail!("{}: {e}", r["name"]);
            }
        }
        return Ok(());
    }
    if args[1] == "--spice" {
        // A short-lived child of the simulation, see src/project/spice.rs.
        return project::spice(args.get(2).map_or("", String::as_str));
    }
    attach_console(args[1] == "--console");
    if args[1] == "--console" {
        if let Err(e) = console::run() {
            eprintln!("{e:#}\nPress Enter to close.");
            let _ = std::io::stdin().read_line(&mut String::new());
            std::process::exit(2)
        }
        return Ok(());
    }
    if args.len() == 2 && args[1] == "mcp" {
        return api::serve(None);
    }
    if args.len() < 3 {
        println!(
            "CircuitForge {}\nUsage: circuitforge mcp\n       circuitforge <board.kicad_pcb> <inspect|preview|draft|layout|validate|transaction|manufacture|mcp> [JSON or @file]\nExample: circuitforge samples/Probe/Probe.kicad_pcb inspect",
            env!("CARGO_PKG_VERSION")
        );
        return Ok(());
    }
    let p = project::Project::new(&args[1])?;
    if args[2] == "mcp" {
        return api::serve(Some(p));
    }
    let raw = args.get(3).map(String::as_str).unwrap_or("{}");
    let data = if let Some(file) = raw.strip_prefix('@') {
        std::fs::read_to_string(file)?
    } else {
        raw.to_owned()
    };
    let input: serde_json::Value = serde_json::from_str(&data)?;
    let out = if args[2] == "inspect" && input["query"] == "full" {
        api::call(&p, &args[2], input)?
    } else {
        api::checked_call(&p, &args[2], input)?
    };
    println!("{}", out);
    if out["validation"]["allowed"] == false {
        std::process::exit(3)
    }
    Ok(())
}
fn main() {
    if let Err(e) = run() {
        eprintln!("{}", json!({"error":format!("{e:#}")}));
        std::process::exit(2)
    }
}

/// Give command-line modes a console. Pipes from MCP hosts and scripts are
/// inherited as is; otherwise attach to the parent terminal, or open a new
/// console window when `create` is set (the interactive console mode).
fn attach_console(create: bool) {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetStdHandle(id: u32) -> isize;
            fn AttachConsole(pid: u32) -> i32;
            fn AllocConsole() -> i32;
        }
        unsafe {
            let out = GetStdHandle(-11i32 as u32);
            if out != 0 && out != -1 {
                return;
            }
            if AttachConsole(u32::MAX) == 0 && create {
                AllocConsole();
            }
        }
    }
    #[cfg(not(windows))]
    let _ = create;
}
