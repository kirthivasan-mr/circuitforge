//! A private loopback session per editor. The GUI shares the CLI transaction code.
use crate::project::Project;
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
    time::{Duration, Instant},
};
use tiny_http::{Header, Method, Response, Server};

#[cfg(windows)]
fn hidden(bin: &str) -> Command {
    use std::os::windows::process::CommandExt;
    let mut c = Command::new(bin);
    c.env_remove("CIRCUITFORGE_AI_KEY");
    c.creation_flags(0x08000000);
    c
}
/// Ask for a project to open. None when the user cancels.
fn pick() -> Result<Option<String>> {
    #[cfg(windows)]
    return crate::dialog::ask(crate::dialog::Ask::Open);
    #[cfg(not(windows))]
    zenity(&["--file-filter=*.kicad_pcb *.kicad_pro *.kicad_sch"])
}
/// Ask for a downloaded part file. None when the user cancels.
fn pick_part(kind: &str) -> Result<Option<String>> {
    #[cfg(windows)]
    return crate::dialog::ask(crate::dialog::Ask::Part(kind.to_owned()));
    #[cfg(not(windows))]
    zenity(&[match kind {
        "symbol" => "--file-filter=*.kicad_sym *.lib *.zip",
        "footprint" => "--file-filter=*.kicad_mod *.zip",
        "zip" => "--file-filter=*.zip",
        _ => "--file-filter=*.step *.stp *.wrl *.zip",
    }])
}
/// Ask where to save a copy of a file. None when the user cancels.
fn pick_save(name: &str) -> Result<Option<String>> {
    #[cfg(windows)]
    return crate::dialog::ask(crate::dialog::Ask::Save(name.to_owned()));
    #[cfg(not(windows))]
    zenity(&[
        "--save",
        "--confirm-overwrite",
        &format!("--filename={name}"),
    ])
}
#[cfg(not(windows))]
fn zenity(args: &[&str]) -> Result<Option<String>> {
    let out = Command::new("zenity")
        .arg("--file-selection")
        .args(args)
        .output()?;
    let file = String::from_utf8(out.stdout)?;
    Ok(Some(file.trim().to_owned()).filter(|f| !f.is_empty()))
}
/// Open the workspace as a frameless app window. Returns true when it is an
/// app-mode window that the page may minimize or close through /window.
fn open_window(url: &str) -> Result<bool> {
    #[cfg(windows)]
    {
        // A private browser profile gives CircuitForge its own browser process,
        // so the window flags below apply even while the user's browser is open.
        let profile = std::env::var_os("LOCALAPPDATA")
            .map(|d| PathBuf::from(d).join("CircuitForge").join("Browser"));
        for bin in [
            r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
            r"C:\Program Files\Google\Chrome\Application\chrome.exe",
        ] {
            if Path::new(bin).exists() {
                Command::new(bin)
                    .env_remove("CIRCUITFORGE_AI_KEY")
                    .arg(format!("--app={url}"))
                    .args(
                        profile
                            .as_ref()
                            .map(|p| format!("--user-data-dir={}", p.display())),
                    )
                    .args([
                        "--no-first-run",
                        "--no-default-browser-check",
                        // Keep the private profile signed out: no account sync,
                        // synced extensions or welcome tabs in the workspace.
                        "--disable-sync",
                        "--disable-extensions",
                        "--disable-features=msImplicitSignin,msEdgeSyncConsent,msEdgeWelcomePage",
                        "--window-size=1480,940",
                    ])
                    .spawn()?;
                return Ok(true);
            }
        }
        hidden("rundll32.exe")
            .args(["url.dll,FileProtocolHandler", url])
            .spawn()?;
    }
    #[cfg(not(windows))]
    Command::new("xdg-open")
        .env_remove("CIRCUITFORGE_AI_KEY")
        .arg(url)
        .spawn()?;
    Ok(false)
}
/// Minimize, maximize, restore or close the workspace window. It acts only
/// on a browser window whose title matches the page's own title exactly,
/// preferring the foreground window (the one the user just clicked in).
///
/// "Maximize" fills the monitor's work area with the browser's title bar
/// placed just above it, so only the page's own header shows. `inner` is the
/// page viewport in physical pixels, which gives the frame sizes.
#[cfg(windows)]
fn window_command(action: &str, title: &str, inner: (i32, i32)) -> Value {
    type Hwnd = isize;
    #[repr(C)]
    #[derive(Default, Clone, Copy)]
    struct Rect {
        l: i32,
        t: i32,
        r: i32,
        b: i32,
    }
    #[repr(C)]
    #[derive(Default)]
    struct MonitorInfo {
        size: u32,
        monitor: Rect,
        work: Rect,
        flags: u32,
    }
    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetForegroundWindow() -> Hwnd;
        fn FindWindowExW(parent: Hwnd, after: Hwnd, class: *const u16, title: *const u16) -> Hwnd;
        fn IsWindowVisible(h: Hwnd) -> i32;
        fn IsZoomed(h: Hwnd) -> i32;
        fn GetWindowTextW(h: Hwnd, s: *mut u16, n: i32) -> i32;
        fn ShowWindow(h: Hwnd, c: i32) -> i32;
        fn PostMessageW(h: Hwnd, m: u32, w: usize, l: isize) -> i32;
        fn GetWindowRect(h: Hwnd, r: *mut Rect) -> i32;
        fn SetWindowPos(h: Hwnd, after: Hwnd, x: i32, y: i32, w: i32, h2: i32, f: u32) -> i32;
        fn MonitorFromWindow(h: Hwnd, f: u32) -> isize;
        fn GetMonitorInfoW(m: isize, i: *mut MonitorInfo) -> i32;
        fn SetThreadDpiAwarenessContext(c: isize) -> isize;
    }
    let fail = json!({"ok": false});
    if title.is_empty() {
        return fail;
    }
    unsafe {
        // Work in physical pixels, like the browser window does.
        SetThreadDpiAwarenessContext(-4);
        let text = |h: Hwnd| {
            let mut buf = [0u16; 512];
            let n = GetWindowTextW(h, buf.as_mut_ptr(), buf.len() as i32).max(0) as usize;
            String::from_utf16_lossy(&buf[..n])
        };
        let mut h = GetForegroundWindow();
        if h == 0 || text(h) != title {
            let wide: Vec<u16> = title.encode_utf16().chain([0]).collect();
            h = 0;
            loop {
                let next = FindWindowExW(0, h, std::ptr::null(), wide.as_ptr());
                h = next;
                if next == 0 || IsWindowVisible(next) != 0 {
                    break;
                }
            }
            if h == 0 {
                return fail;
            }
        }
        let mut win = Rect::default();
        GetWindowRect(h, &mut win);
        let mut mon = MonitorInfo {
            size: std::mem::size_of::<MonitorInfo>() as u32,
            ..Default::default()
        };
        GetMonitorInfoW(MonitorFromWindow(h, 2), &mut mon);
        let work = mon.work;
        // Frameless maximize puts the window top above the work area.
        let maximized = win.t < work.t && win.l <= work.l && win.r >= work.r;
        let (w, h2) = (work.r - work.l, work.b - work.t);
        const SHOW: u32 = 0x0040 | 0x0004 | 0x0010; // SHOWWINDOW | NOZORDER | NOACTIVATE
        match action {
            "minimize" => {
                ShowWindow(h, 6);
            }
            "close" => {
                PostMessageW(h, 0x10, 0, 0);
            }
            "maximize" => {
                if IsZoomed(h) != 0 {
                    // Leave the system maximized state first; the page measures again.
                    ShowWindow(h, 9);
                    return json!({"ok": true, "retry": true});
                }
                let (iw, ih) = inner;
                let (ow, oh) = (win.r - win.l, win.b - win.t);
                if iw <= 0 || ih <= 0 || iw > ow || ih > oh {
                    return fail;
                }
                let side = (ow - iw) / 2;
                let top = oh - ih - side;
                SetWindowPos(
                    h,
                    0,
                    work.l - side,
                    work.t - top,
                    w + 2 * side,
                    h2 + top + side,
                    SHOW,
                );
                return json!({"ok": true, "maximized": true});
            }
            "restore" => {
                let (rw, rh) = ((w * 4 / 5).min(1600), (h2 * 17 / 20).min(1000));
                SetWindowPos(
                    h,
                    0,
                    work.l + (w - rw) / 2,
                    work.t + (h2 - rh) / 2,
                    rw,
                    rh,
                    SHOW,
                );
                return json!({"ok": true, "maximized": false});
            }
            "state" => {}
            _ => return fail,
        }
        json!({"ok": true, "maximized": maximized, "zoomed": IsZoomed(h) != 0})
    }
}
#[cfg(not(windows))]
fn window_command(_: &str, _: &str, _: (i32, i32)) -> Value {
    json!({"ok": false})
}
/// The folder with the samples: beside the program, or the source checkout.
pub fn install_root() -> Result<PathBuf> {
    let beside = std::env::current_exe()?.parent().unwrap().to_owned();
    Ok(if beside.join("samples").exists() {
        beside
    } else {
        std::env::current_dir()?
    })
}
/// Marks that this user has seen the introduction. Setup removes it on uninstall.
/// A file, because the page's own storage is lost with each session's port.
const WELCOMED: &str = "welcome-seen";
/// Open the project of the last session, on the sheet that was shown.
fn reopen(file: &Path, sheet: Value, p: &mut Option<Project>) -> Result<Value> {
    ensure!(
        file.is_file(),
        "It was moved, renamed or deleted. Open it from its new place, or choose another project."
    );
    let next = Project::new(&file.to_string_lossy())?.live()?;
    let mut scene = next.scene()?;
    let bare = scene["footprints"].as_array().is_some_and(Vec::is_empty);
    scene["open_sheet"] = if sheet.is_string() {
        sheet
    } else {
        json!(bare)
    };
    crate::active::publish(&next, &scene["revision"])?;
    *p = Some(next);
    Ok(scene)
}
fn action(root: &Path, p: &mut Option<Project>, initial: &str, v: Value) -> Result<Value> {
    let op = v["op"].as_str().context("action")?;
    if op == "open" {
        let file = match v["file"].as_str().unwrap_or_default() {
            // A second tab or refresh must not reset a live follower to the launch board.
            "default" if let Some(current) = p.as_ref() => return current.scene(),
            "default" if initial.is_empty() => {
                // Once per user: shown counts as seen, however the window is closed.
                let dir = crate::active::directory()?;
                let first = !dir.join(WELCOMED).exists();
                if first {
                    std::fs::create_dir_all(&dir)?;
                    std::fs::write(dir.join(WELCOMED), "")?;
                }
                let welcome = first && !crate::update::updated();
                let empty = json!({"empty":true,"welcome":welcome});
                // Go on where the user stopped. Only the first start asks.
                let Some((file, sheet)) = crate::active::last().filter(|_| !welcome) else {
                    return Ok(empty);
                };
                return Ok(reopen(&file, sheet, p).unwrap_or_else(|e| {
                    let mut empty = empty;
                    empty["message"] = json!(format!(
                        "Your last project {} could not be opened. {e:#}",
                        file.display()
                    ));
                    empty
                }));
            }
            "default" => initial.to_owned(),
            "upgrade" => p
                .as_ref()
                .context("Open a project first")?
                .upgrade_copy(v["revision"].as_str().context("revision required")?)?
                .path()
                .to_string_lossy()
                .into_owned(),
            "new" => {
                let parent = v["parent"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .map(PathBuf::from)
                    .unwrap_or(crate::active::documents()?);
                Project::create(
                    &root.join("samples/Blank"),
                    v["name"].as_str().context("project name")?,
                    &parent,
                )?
                .path()
                .to_string_lossy()
                .into_owned()
            }
            "example" => crate::project::examples::copy(
                &root.join("samples"),
                v["name"].as_str().context("example name")?,
                &crate::active::documents()?,
            )?
            .path()
            .to_string_lossy()
            .into_owned(),
            "pick" => match pick()? {
                Some(file) => file,
                None => return Ok(json!({"cancelled":true})),
            },
            "path" => v["path"].as_str().context("board path")?.to_owned(),
            _ => bail!("unknown source"),
        };
        let next = Project::new(&file)?.live()?;
        let mut scene = next.scene()?;
        scene["open_sheet"] = json!(file.ends_with(".kicad_sch") || v["file"] == "new");
        crate::active::publish(&next, &scene["revision"])?;
        *p = Some(next);
        return Ok(scene);
    }
    if op == "view" {
        let current = p.as_ref().context("Open a project first")?;
        crate::active::save_view(current, &v["sheet"])?;
        return Ok(json!({}));
    }
    // A window without a project shows the one an agent just made.
    if op == "requested" {
        return Ok(json!({"path":crate::active::take_request()}));
    }
    if op == "examples" {
        return Ok(json!({"examples":crate::project::examples::list(&root.join("samples"))}));
    }
    if op == "fab_save" {
        // Copy a manufacturing ZIP generated beside the open project to a place the user picks.
        let current = p.as_ref().context("Open a project first")?;
        let src = PathBuf::from(v["path"].as_str().context("ZIP path")?).canonicalize()?;
        let name = src
            .file_name()
            .and_then(|n| n.to_str())
            .context("ZIP name")?
            .to_owned();
        let project_parent = current
            .path()
            .parent()
            .and_then(Path::parent)
            .map(Path::to_owned);
        ensure!(
            src.is_file()
                && name.ends_with(".zip")
                && name.contains("-manufacturing-")
                && src.parent() == project_parent.as_deref(),
            "only manufacturing ZIPs of the open project can be saved"
        );
        let Some(dest) = pick_save(&name)? else {
            return Ok(json!({"saved": null}));
        };
        if PathBuf::from(&dest).canonicalize().ok() != Some(src.clone()) {
            std::fs::copy(&src, &dest)?;
        }
        return Ok(json!({"saved": dest}));
    }
    if op == "welcome" {
        let kicad = !cfg!(windows) || crate::project::cli().is_file();
        return Ok(json!({"kicad":kicad}));
    }
    if op == "update_progress" {
        return Ok(crate::update::progress());
    }
    if op == "updated" {
        return Ok(crate::update::finished());
    }
    if op == "agents" {
        return Ok(json!({"agents":crate::agents::list()?}));
    }
    if op == "connect" {
        let ids: Option<Vec<&str>> = v["agents"]
            .as_array()
            .context("agents")?
            .iter()
            .map(Value::as_str)
            .collect();
        return Ok(json!({"results":crate::agents::connect(&ids.context("agents")?)?}));
    }
    if op == "mcp_info" {
        let exe = std::env::current_exe()?;
        let config = crate::active::mcp_config()?;
        return Ok(
            json!({"exe":exe,"board":p.as_ref().map(Project::path),"args":["mcp"],"config":{"mcpServers":{"circuitforge":config}},"parent":crate::active::documents()?}),
        );
    }
    #[cfg(windows)]
    if op == "pick_parent" {
        let start = v["parent"].as_str().unwrap_or_default().to_owned();
        return Ok(json!({"path":crate::dialog::ask(crate::dialog::Ask::Folder(start))?}));
    }
    #[cfg(windows)]
    if op == "projects_folder" {
        let dir = crate::active::documents()?;
        std::fs::create_dir_all(&dir)?;
        // The shell does not accept forward slashes.
        let dir = dir.to_string_lossy().replace('/', "\\");
        Command::new("explorer.exe").arg(dir).spawn()?;
        return Ok(json!({}));
    }
    #[cfg(windows)]
    if matches!(op, "reveal" | "kicad" | "terminal") {
        let path = p.as_ref().context("Open a project first")?.path();
        let path = path.to_string_lossy();
        let path = Path::new(path.strip_prefix(r"\\?\").unwrap_or(&path));
        if op == "reveal" {
            Command::new("explorer.exe")
                .arg(path.parent().unwrap())
                .spawn()?;
        } else if op == "terminal" {
            use std::os::windows::process::CommandExt;
            const NEW_CONSOLE: u32 = 0x10;
            Command::new("powershell.exe")
                .env_remove("CIRCUITFORGE_AI_KEY")
                .arg("-NoLogo")
                .current_dir(path.parent().unwrap())
                .creation_flags(NEW_CONSOLE)
                .spawn()?;
        } else {
            Command::new(crate::project::cli().with_file_name("kicad.exe"))
                .arg(path.with_extension("kicad_pro"))
                .spawn()?;
        }
        return Ok(json!({}));
    }
    if op == "agent_open" {
        // Follow mode (view only): move to the version of this project the agent is on.
        let current = p.as_ref().context("Open a project first")?;
        let next = current
            .open_family(v["path"].as_str().context("export path")?)?
            .live()?;
        let mut scene = next.scene()?;
        scene["follow"] = json!("commit");
        *p = Some(next);
        return Ok(scene);
    }
    let project = p.as_ref().context("Open a project first")?;
    match op {
        "import_part" => project.import_part(&v),
        "pin_types" => Ok(json!({"changed":project.pin_changes()?})),
        "placement" => project.placement(),
        "imported_parts" => project.imported_parts(),
        "edit_part" => project.edit_part(&v),
        "delete_part" => project.delete_part(&v),
        "pick_part" => Ok(json!({"path":pick_part(v["kind"].as_str().unwrap_or_default())?})),
        "catalog" => project.catalog(&v, &Value::Null, true),
        "component" => circuitforge_core::board::value::preview(&v),
        // The workspace plans drawn wires with the same planner as cf_draft.
        "wires" => {
            use circuitforge_core::board::wiring;
            let field = |k: &str| v[k].clone();
            let existing: Vec<(String, [wiring::P; 2])> =
                serde_json::from_value(field("existing")).context("existing")?;
            let have: std::collections::HashSet<wiring::P> =
                serde_json::from_value(field("junctions")).context("junctions")?;
            let paths: Vec<Vec<wiring::P>> =
                serde_json::from_value(field("paths")).context("paths")?;
            let pins: Vec<(String, wiring::P)> =
                serde_json::from_value(field("pins")).context("pins")?;
            Ok(json!(wiring::plan(&existing, &have, &paths, &pins)?))
        }
        "draft_save" => project.save_draft(
            v["revision"].as_str().context("missing revision")?,
            &v["draft"],
        ),
        "draft_load" => project.load_draft(),
        "draft_discard" => project.discard_draft(),
        "ai_settings" => Ok(crate::chat::settings()),
        "chat" => crate::chat::complete(&v),
        "load" => project.scene(),
        "disk" => project.state(),
        "erc" => project.electrical(
            v["revision"].as_str().context("missing revision")?,
            "erc",
            None,
            v["offset"].as_u64().unwrap_or(0) as usize,
        ),
        "check" => project.baseline(v["revision"].as_str().context("missing revision")?),
        "manufacture" => {
            let list = |k: &str| -> Vec<String> {
                serde_json::from_value(v[k].clone()).unwrap_or_default()
            };
            project.manufacture(
                v["revision"].as_str().context("revision required")?,
                &list("accept"),
                &list("outputs"),
            )
        }
        "simulate" => project.simulate(
            v["revision"].as_str().context("revision required")?,
            match &v["conditions"] {
                Value::Null => None,
                c => Some(serde_json::from_value(c.clone())?),
            },
        ),
        "simulation_names" => {
            project.simulation_names(v["revision"].as_str().context("revision required")?)
        }
        "fab_profiles" => {
            use crate::project::quality;
            let (profiles, problem) = quality::profiles();
            Ok(json!({"profiles":profiles,"problem":problem,"file":quality::profile_file()?}))
        }
        "layout" => project.layout(
            v["revision"].as_str().context("revision required")?,
            &[],
            &Default::default(),
            &Default::default(),
        ),
        "draft" => {
            let mut draft = v["draft"].clone();
            // Tracks that the user draws stay as they are drawn.
            if draft.is_object() && draft["straighten"].is_null() {
                draft["straighten"] = json!(false);
            }
            project.draft(serde_json::from_value(draft)?)
        }
        "batch" => project.batch(serde_json::from_value(v["moves"].clone())?),
        "validate" => crate::api::call(project, "validate", v),
        "transaction" => crate::api::call(project, "transaction", v),
        "agent_frame" => project.frame(v["frame"].as_str().context("frame required")?),
        "agent_feed" => project.feed(v["after"].as_u64().unwrap_or(0)),
        "agent_candidate" => project.candidate_scene(v["tx"].as_str().context("transaction")?),
        "ping" => Ok(json!({})),
        "progress" => Ok(crate::project::progress()),
        "cancel" => {
            crate::project::cancel();
            Ok(json!({}))
        }
        _ => bail!("unknown operation"),
    }
}
// Serve only the modules the viewer uses. three.js 0.180.0 (MIT) is vendored
// unmodified in ui/vendor/three and embedded, so the 3D tab works offline in
// any copy of the executable. Rewrite the bare import locally so the
// workspace CSP needs no inline script or import map.
fn three_module(url: &str) -> Option<String> {
    let source = match url {
        "/three/three.module.js" => include_str!("../ui/vendor/three/three.module.js"),
        "/three/three.core.js" => include_str!("../ui/vendor/three/three.core.js"),
        "/three/loaders/GLTFLoader.js" => include_str!("../ui/vendor/three/GLTFLoader.js"),
        "/three/controls/OrbitControls.js" => {
            include_str!("../ui/vendor/three/OrbitControls.js")
        }
        "/three/utils/BufferGeometryUtils.js" => {
            include_str!("../ui/vendor/three/BufferGeometryUtils.js")
        }
        _ => return None,
    };
    Some(source.replace("from 'three'", "from '/three/three.module.js'"))
}
/// Count and first references, limited to safe header characters.
fn missing_header(refs: &[String]) -> String {
    let names: Vec<_> = refs
        .iter()
        .filter(|r| r.len() <= 32 && r.chars().all(|c| c.is_ascii_graphic() && c != ','))
        .take(100)
        .map(String::as_str)
        .collect();
    format!("{};{}", refs.len(), names.join(","))
}
fn header(k: &str, v: &str) -> Header {
    Header::from_bytes(k.as_bytes(), v.as_bytes()).unwrap()
}
pub fn start(args: &[String]) -> Result<()> {
    let root = install_root()?;
    let initial = args
        .iter()
        .skip(1)
        .find(|s| !s.starts_with("--"))
        .map(PathBuf::from)
        .unwrap_or_default();
    let server = Server::http("127.0.0.1:0").map_err(|e| anyhow::anyhow!("{e}"))?;
    let host = server.server_addr().to_string();
    let mut key = [0u8; 32];
    getrandom::fill(&mut key).map_err(|_| anyhow::anyhow!("session randomness unavailable"))?;
    let key = key.iter().map(|v| format!("{v:02x}")).collect::<String>();
    let url = format!("http://{host}/#{key}");
    if args.get(1).is_some_and(|s| s == "--serve") {
        println!("{url}");
        std::io::stdout().flush()?;
        return serve(server, host, key, root, initial, false, true);
    }
    // CircuitForge's own frameless window; a browser app window if WebView2 is unavailable.
    #[cfg(windows)]
    match crate::native::open(&url) {
        Ok(window) => {
            std::thread::spawn(move || {
                if let Err(e) = serve(server, host, key, root, initial, false, false) {
                    eprintln!("{e:#}");
                }
                std::process::exit(0)
            });
            window.run()
        }
        Err(e) => eprintln!("Native window unavailable ({e:#}); opening a browser window."),
    }
    let app_window = open_window(&url)?;
    serve(server, host, key, root, initial, app_window, true)
}
/// Operations that wait for KiCad. None of them changes which project is open.
const LONG: [&str; 9] = [
    "simulate",
    "simulation_names",
    "check",
    "draft",
    "batch",
    "erc",
    "layout",
    "manufacture",
    "transaction",
];
/// Answer the workspace page. With `idle_exit` the session ends after five
/// minutes without requests (the browser window was closed).
fn serve(
    server: Server,
    host: String,
    key: String,
    root: PathBuf,
    initial: PathBuf,
    app_window: bool,
    idle_exit: bool,
) -> Result<()> {
    let mut project: Option<Project> = None;
    let mut last = Instant::now();
    // 3D exports still running on their own threads.
    let exports = Arc::new(());
    while !idle_exit || last.elapsed() < Duration::from_secs(300) || Arc::strong_count(&exports) > 1
    {
        let Some(mut req) = server.recv_timeout(Duration::from_secs(3))? else {
            continue;
        };
        let has = |k: &'static str, val: &str| {
            req.headers()
                .iter()
                .any(|h| h.field.equiv(k) && h.value.as_str() == val)
        };
        if !has("Host", &host) {
            let _ = req.respond(Response::empty(403));
            continue;
        }
        let authorized = has("X-Session", &key) && has("Origin", &format!("http://{host}"));
        if req.method() == &Method::Post && req.url() == "/window" && authorized {
            let v: Value = serde_json::from_reader(req.as_reader().take(4096)).unwrap_or_default();
            let action = v["action"].as_str().unwrap_or("");
            let inner = (
                v["inner"][0].as_i64().unwrap_or(0) as i32,
                v["inner"][1].as_i64().unwrap_or(0) as i32,
            );
            let mut out = if !app_window {
                json!({"ok": false})
            } else if action == "status" {
                json!({"ok": true})
            } else {
                window_command(action, v["title"].as_str().unwrap_or(""), inner)
            };
            out["app"] = json!(app_window);
            let ok = out["ok"] == true;
            let body = out.to_string();
            let _ = req.respond(
                Response::from_string(body)
                    .with_header(header("Content-Type", "application/json"))
                    .with_header(header("Cache-Control", "no-store")),
            );
            if action == "close" && ok {
                break;
            }
            continue;
        }
        if req.method() == &Method::Post && req.url() == "/board.glb" && authorized {
            last = Instant::now();
            // Large boards take KiCad most of a minute. Export on another thread
            // so the page, the agent feed and edits keep working.
            let project = project.clone();
            let running = exports.clone();
            std::thread::spawn(move || {
                let _running = running;
                let result = (|| {
                    let input: Value = serde_json::from_reader(req.as_reader().take(4096))?;
                    project
                        .context("Open a project first")?
                        .glb(input["revision"].as_str().context("missing revision")?)
                })();
                let response = match result {
                    Ok(glb) => Response::from_data(glb.bytes)
                        .with_header(header("Content-Type", "model/gltf-binary"))
                        .with_header(header("X-Missing-Models", &missing_header(&glb.missing))),
                    Err(e) => Response::from_string(format!("{e:#}")).with_status_code(400),
                };
                let _ = req.respond(response.with_header(header("Cache-Control", "no-store")));
            });
            continue;
        }
        let (mime, body) = match (req.method(), req.url()) {
            (&Method::Get, "/") => ("text/html", include_str!("../ui/index.html").to_string()),
            (&Method::Get, "/viewer.js") => (
                "text/javascript",
                include_str!("../ui/viewer.js").to_string(),
            ),
            (&Method::Get, url) if url.starts_with("/three/") => {
                let Some(body) = three_module(url) else {
                    let _ = req.respond(Response::empty(404));
                    continue;
                };
                ("text/javascript", body)
            }
            // One file for all editor scripts, so the browser asks only once.
            (&Method::Get, "/app.js") => (
                "text/javascript",
                concat!(
                    include_str!("../ui/app.js"),
                    "\n",
                    include_str!("../ui/studio.js"),
                    "\n",
                    include_str!("../ui/text.js"),
                    "\n",
                    include_str!("../ui/copper.js"),
                    "\n",
                    include_str!("../ui/pours.js"),
                    "\n",
                    include_str!("../ui/group.js"),
                    "\n",
                    include_str!("../ui/steps.js"),
                    "\n",
                    include_str!("../ui/import.js"),
                    "\n",
                    include_str!("../ui/pins.js"),
                    "\n",
                    include_str!("../ui/footprint.js"),
                    "\n",
                    include_str!("../ui/advice.js"),
                    "\n",
                    include_str!("../ui/autoroute.js"),
                    "\n",
                    include_str!("../ui/simulate.js"),
                    "\n",
                    include_str!("../ui/tutorial.js"),
                    "\n",
                    include_str!("../ui/chat.js"),
                    "\n",
                    include_str!("../ui/welcome.js")
                )
                .to_string(),
            ),
            (&Method::Get, "/favicon.svg") => (
                "image/svg+xml",
                include_str!("../assets/icon.svg").to_string(),
            ),
            (&Method::Get, "/style.css") => {
                ("text/css", include_str!("../ui/style.css").to_string())
            }
            (&Method::Post, "/api") if authorized => {
                let input: Result<Value> =
                    serde_json::from_reader(req.as_reader().take(16 << 20)).map_err(Into::into);
                let op = input
                    .as_ref()
                    .ok()
                    .and_then(|v| v["op"].as_str())
                    .unwrap_or_default();
                // The internet may be slow, so the page never waits for it.
                if matches!(op, "update" | "update_install") {
                    last = Instant::now();
                    let (install, running) = (op == "update_install", exports.clone());
                    let project = project.clone().filter(|_| install);
                    std::thread::spawn(move || {
                        let _running = running;
                        let body = if install {
                            // The new version opens what this window shows, not what
                            // another one opened later.
                            if let Some(p) = &project
                                && let Ok(scene) = p.scene()
                            {
                                let _ = crate::active::publish(p, &scene["revision"]);
                            }
                            crate::update::install()
                        } else {
                            crate::update::check()
                        }
                        .unwrap_or_else(|e| json!({"error":format!("{e:#}")}))
                        .to_string();
                        let _ = req.respond(
                            Response::from_string(body)
                                .with_header(header(
                                    "Content-Type",
                                    "application/json; charset=utf-8",
                                ))
                                .with_header(header("Cache-Control", "no-store")),
                        );
                    });
                    continue;
                }
                // Checks run KiCad for a while. Another thread does them, so that the
                // page can show progress and cancel.
                if LONG.contains(&op) && project.is_some() {
                    last = Instant::now();
                    let mut project = project.clone();
                    let (root, initial, running) = (root.clone(), initial.clone(), exports.clone());
                    crate::project::begin();
                    std::thread::spawn(move || {
                        let _running = running;
                        let body = input
                            .and_then(|v| {
                                action(&root, &mut project, &initial.to_string_lossy(), v)
                            })
                            .unwrap_or_else(|e| json!({"error":format!("{e:#}")}))
                            .to_string();
                        // A late cancel must not stop what comes next.
                        crate::project::begin();
                        let _ = req.respond(
                            Response::from_string(body)
                                .with_header(header(
                                    "Content-Type",
                                    "application/json; charset=utf-8",
                                ))
                                .with_header(header("Cache-Control", "no-store")),
                        );
                    });
                    continue;
                }
                let result =
                    input.and_then(|v| action(&root, &mut project, &initial.to_string_lossy(), v));
                last = Instant::now();
                (
                    "application/json",
                    result
                        .unwrap_or_else(|e| json!({"error":format!("{e:#}")}))
                        .to_string(),
                )
            }
            _ => {
                let _ = req.respond(Response::empty(404));
                continue;
            }
        };
        let _=req.respond(Response::from_string(body).with_header(header("Content-Type",&format!("{mime}; charset=utf-8"))).with_header(header("Cache-Control","no-store")).with_header(header("Content-Security-Policy","default-src 'self'; style-src 'self' 'unsafe-inline'; frame-ancestors 'none'; base-uri 'none'")));
    }
    Ok(())
}

#[cfg(test)]
#[path = "../vendor/tiny_http/src/util/task_pool.rs"]
mod task_pool;
#[cfg(test)]
mod tests {
    use super::*;
    /// A page opens several connections at once and keeps them, and each holds a
    /// thread of the web server. None may wait until another one is closed.
    #[test]
    fn every_connection_gets_a_thread() {
        for round in 0..100 {
            let pool = task_pool::TaskPool::new();
            // Its first threads are idle now.
            std::thread::sleep(Duration::from_millis(5));
            let (started, running) = std::sync::mpsc::channel();
            let close = Arc::new(std::sync::Barrier::new(9));
            for _ in 0..8 {
                let (started, close) = (started.clone(), close.clone());
                pool.spawn(Box::new(move || {
                    started.send(()).unwrap();
                    close.wait();
                }));
            }
            for i in 0..8 {
                let begun = running.recv_timeout(Duration::from_secs(5));
                assert!(begun.is_ok(), "round {round}: {i} of 8 connections run");
            }
            close.wait();
        }
    }
}
