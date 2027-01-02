"""Build the release and exercise identical setup tasks with isolated registration."""

import lab  # noqa: F401
import json, os, re, subprocess, sys, tempfile, time, tomllib
from pathlib import Path

root = Path(tempfile.mkdtemp(dir=".lab")).resolve()
print(root, flush=True)
# Executable to package: the root one, or another build passed as an argument.
packaged = Path(next((a for a in sys.argv[1:] if a[0] != "-"), "CircuitForge.exe")).resolve()
source = f"/DExeSource={packaged}"


def log_text(index):
    return (root / f"install{index}.log").read_text(encoding="utf-8-sig")


compiler = next(
    p
    for p in [
        Path(os.environ.get("ISCC", "")),
        *(
            Path(os.environ.get(k, "")) / name / "ISCC.exe"
            for k, name in [
                ("LOCALAPPDATA", "Programs/Inno Setup 6"),
                ("ProgramFiles(x86)", "Inno Setup 6"),
                ("ProgramFiles", "Inno Setup 6"),
            ]
        ),
    ]
    if p.is_file()
)
if not Path("target/installer-samples").is_dir():
    from package_samples import stage
    stage()
if "--no-build" not in sys.argv:
    subprocess.run([compiler, "/Q", source, "installer/CircuitForge.iss"], check=True)
setup = Path("CircuitForge-Setup-0.4.12.exe")
assert setup.is_file()
# Test-only setup disables uninstall registration and user WebView cleanup.
subprocess.run(
    [compiler, "/Q", "/DSmokeTest", source, f"/O{root}", "installer/CircuitForge.iss"],
    check=True,
)
app = root / "Application Folder"
exe = app / "CircuitForge.exe"


def agent(program):
    """A background copy, as an agent keeps it running."""
    return subprocess.Popen(
        [program, "mcp"], stdin=subprocess.PIPE, stdout=subprocess.DEVNULL
    )


# A copy in another folder must survive every install and the uninstall.
elsewhere = root / "Elsewhere/CircuitForge.exe"
elsewhere.parent.mkdir()
elsewhere.write_bytes(packaged.read_bytes())
bystander = agent(elsewhere)
for index, tasks in enumerate(
    ["", "antigravity", "claude,codex", "antigravity,claude"]
):
    profile = root / f"Test Account {index}"
    env = dict(
        os.environ,
        USERPROFILE=str(profile),
        APPDATA=str(profile / "AppData/Roaming"),
        LOCALAPPDATA=str(profile / "AppData/Local"),
    )
    paths = {
        "antigravity": profile / ".gemini/config/mcp_config.json",
        "claude": Path(env["APPDATA"]) / "Claude/claude_desktop_config.json",
    }
    original = {
        "mcpServers": {
            "other": {"command": "keep"},
            "circuitforge": {"args": ["old", "mcp"]},
        },
        "theme": "dark",
    }
    for path in paths.values():
        path.parent.mkdir(parents=True, exist_ok=True)
        if index != 3:
            path.write_text(json.dumps(original), encoding="utf-8-sig")
    if index:
        (profile / ".codex").mkdir()
    # Updates run while two agents are connected.
    connected = [agent(exe), agent(exe)] if index else []
    if index:
        time.sleep(0.5)
        assert all(p.poll() is None for p in connected)
    subprocess.run(
        [
            root / setup.name,
            "/VERYSILENT",
            "/SUPPRESSMSGBOXES",
            "/NORESTART",
            "/CURRENTUSER",
            "/NOICONS",
            f"/TASKS={tasks}",
            f"/DIR={app}",
            f"/LOG={root / f'install{index}.log'}",
        ],
        check=True,
        timeout=180,
        env=env,
    )
    assert exe.read_bytes() == packaged.read_bytes()
    assert all(p.wait(5) is not None for p in connected)
    assert log_text(index).count("Closing agent copy") == len(connected)
    assert bystander.poll() is None
    log = log_text(index)
    offered = re.findall(r"Agent found: (\w+)", log)
    assert offered == (["claude", "codex"] if index else ["claude"]), offered
    for name, path in paths.items():
        cfg = json.loads(path.read_text(encoding="utf-8-sig"))
        if name not in tasks:
            assert cfg == original
            continue
        assert cfg["mcpServers"]["circuitforge"] == dict(
            command=str(exe), args=["mcp"]
        ), cfg
        if index != 3:
            assert (
                cfg["mcpServers"]["other"] == original["mcpServers"]["other"]
                and cfg["theme"] == "dark"
            )
            assert any(
                json.loads(p.read_text(encoding="utf-8-sig")) == original
                for p in profile.rglob(f"agent-settings-backup/{name}-*.bak")
            )
    codex = profile / ".codex/config.toml"
    assert codex.exists() == ("codex" in tasks)
    if codex.exists():
        table = tomllib.loads(codex.read_text())["mcp_servers"]["circuitforge"]
        assert table == dict(command=str(exe), args=["mcp"]), table
    print("PASS installation tasks", tasks or "none", flush=True)
for sample in [
    "Blank/Blank.kicad_pcb",
    "Divider/Divider.kicad_sch",
    "Probe/Probe.kicad_pcb",
    "TinyTapeout/tinytapeout-demo.kicad_pcb",
    "Examples/examples.json",
    "Examples/Button LED/Button LED.kicad_pcb",
]:
    assert (app / "samples" / sample).is_file()
assert not any(
    p.name == ".circuitforge" or p.suffix in (".lck", ".kicad_prl")
    for p in app.rglob("*")
)
assert (app / "docs/TUTORIAL.md").is_file()
assert (app / "LICENSE").read_bytes() == Path("LICENSE").read_bytes()
assert "three.js" in (app / "THIRD-PARTY.txt").read_text(encoding="utf8")
bad = paths["claude"]
bad.write_bytes(b"{bad")
assert (
    subprocess.run(
        [exe, "--configure-mcp", "claude"], env=env, capture_output=True
    ).returncode
    != 0
)
assert bad.read_bytes() == b"{bad"
subprocess.run([sys.executable, "tests/live_project.py", exe], check=True)


def copies():
    """Process ids and command lines of the programs in the test folder."""
    found = subprocess.check_output(
        [
            "powershell",
            "-NoProfile",
            "-Command",
            "Get-CimInstance Win32_Process -Filter \"Name='CircuitForge.exe'\" |"
            " ForEach-Object { \"$($_.ProcessId)|$($_.ExecutablePath)|$($_.CommandLine)\" }",
        ],
        text=True,
    )
    rows = [line.split("|", 2) for line in found.splitlines() if line.count("|") >= 2]
    return {int(i): line for i, path, line in rows if Path(path) == exe}


# An update that cannot replace a file brings the old version back.
window = subprocess.Popen([exe, "--serve"], env=env, stdout=subprocess.PIPE)
assert window.stdout.readline().startswith(b"http")
with open(app / "THIRD-PARTY.txt", "rb"):
    failed = subprocess.run(
        [
            root / setup.name,
            "/VERYSILENT",
            "/SUPPRESSMSGBOXES",
            "/NOCLOSEAPPLICATIONS",
            "/NORESTART",
            "/CURRENTUSER",
            f"/UPDATE={window.pid}",
            f"/DIR={app}",
            f"/LOG={root / 'failed.log'}",
        ],
        timeout=180,
        env=env,
    )
assert failed.returncode and window.wait(5) is not None
opened = copies()
for pid in opened:
    subprocess.run(["taskkill", "/F", "/T", "/PID", str(pid)], capture_output=True)
(line,) = opened.values()
assert line.endswith("--gui"), line
print("PASS failed update opens the old version", flush=True)
# The Update button: setup closes the window that asked and opens the new version.
for count in (0, 1):
    connected = [agent(exe) for _ in range(count)]
    window = subprocess.Popen([exe, "--serve"], env=env, stdout=subprocess.PIPE)
    assert window.stdout.readline().startswith(b"http")
    subprocess.run(
        [
            root / setup.name,
            "/SILENT",
            "/NOCANCEL",
            "/NORESTART",
            "/CURRENTUSER",
            f"/UPDATE={window.pid}",
            f"/DIR={app}",
            f"/LOG={root / 'update.log'}",
        ],
        check=True,
        timeout=180,
        env=env,
    )
    assert window.wait(5) is not None and all(p.wait(5) is not None for p in connected)
    opened = copies()
    try:
        (line,) = opened.values()
        assert line.split("--gui")[1].split() == ["--updated"] + ["--agents-closed"] * len(connected), line
    finally:
        for pid in opened:
            subprocess.run(["taskkill", "/F", "/T", "/PID", str(pid)], capture_output=True)
    print("PASS quiet update with", len(connected), "agents", flush=True)
connected = agent(exe)
subprocess.run(
    [next(app.glob("unins*.exe")), "/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"],
    env=env,
    check=True,
    timeout=180,
)
for _ in range(50):
    if not exe.exists():
        break
    time.sleep(0.2)
assert not exe.exists()
assert connected.wait(5) is not None and bystander.poll() is None
bystander.kill()
print(
    "PASS packaged executable, malformed config protection, live workspace and uninstall"
)
