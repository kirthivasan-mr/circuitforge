"""Run against a built executable. All profiles and project files are disposable."""

import lab  # noqa: F401
import json, os, subprocess, sys, tempfile
from pathlib import Path
from playwright.sync_api import sync_playwright

exe = Path(sys.argv[1]).resolve()
root = Path(tempfile.mkdtemp(dir=".lab")).resolve()
print(root, flush=True)
(root / "appdata").mkdir()
(root / "local").mkdir()
env = dict(
    os.environ,
    KICAD_CONFIG_HOME=str(root / "appdata"),
    LOCALAPPDATA=str(root / "local"),
    USERPROFILE=str(root),
    APPDATA=str(root / "appdata"),
)

# KiCad may be installed below the real LOCALAPPDATA, which this test hides.
kicad = Path(os.environ.get("LOCALAPPDATA", "")) / "Programs/KiCad/10.0"
if kicad.is_dir():
    env["PATH"] = str(kicad / "bin") + os.pathsep + env["PATH"]
    env.setdefault("KICAD10_FOOTPRINT_DIR", str(kicad / "share/kicad/footprints"))
    env.setdefault("KICAD10_SYMBOL_DIR", str(kicad / "share/kicad/symbols"))


def start(*args):
    return subprocess.Popen(
        [exe, *args],
        env=env,
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        text=True,
        encoding="utf8",
    )


def tool(name, **kw):
    req = dict(
        id=1,
        jsonrpc="2.0",
        method="tools/call",
        params=dict(name="cf_" + name, arguments=kw),
    )
    mcp.stdin.write(json.dumps(req) + "\n")
    mcp.stdin.flush()
    return json.loads(mcp.stdout.readline())["result"]["structuredContent"]


def closed():
    for (
        name
    ) in "open inspect draft layout validate transaction preview manufacture".split():
        # Agents are told to make the project here, not in their own workspace.
        said = tool(name)["error"]
        assert "No project is open in CircuitForge" in said and "cf_open with new" in said, said


def template():
    return {
        p: p.read_bytes()
        for p in Path("samples/Blank").rglob("*")
        if p.is_file() and p.suffix != ".kicad_prl"
    }


before = template()
mcp = start("mcp")
server = start("--serve")
try:
    closed()
    assert not (root / "local/CircuitForge/active-project.json").exists()
    with sync_playwright() as pw:
        browser = pw.chromium.launch(channel="chrome")
        page = browser.new_page(viewport=dict(width=1440, height=900))
        page.set_default_timeout(12000)
        page.on("pageerror", lambda e: print(e, flush=True))
        page.goto(server.stdout.readline().strip())

        def wait(expr, arg=None):
            for _ in range(120):
                if page.evaluate(expr, arg):
                    return
                page.wait_for_timeout(100)
            raise AssertionError((expr, page.title(), page.inner_text("#openError")))

        def create(name):
            if not page.is_visible("#chooser"):
                page.click("#open")
            page.click("#blank")
            page.fill("#projectName", name)
            wait("document.getElementById('projectParent').value.length>0")
            page.click("#newProject .primary")
            wait("name=>document.title.includes(name)", arg=name)
            assert not page.inner_text("#openError"), page.inner_text("#openError")
            folder = root / "Documents/CircuitForge" / name
            for suffix in ["sch", "pcb", "pro"]:
                assert name in (folder / f"{name}.kicad_{suffix}").read_text()
            data = tool("inspect", query="summary")
            assert str(folder) in data.get("board", ""), data
            return folder, data

        # The first start shows the introduction. Skipping it leads to the chooser.
        page.click("#welcomeSkip")
        page.wait_for_selector("#chooser[open]")
        first, a = create("Demo")
        page.click("#open")
        page.click("#blank")
        page.click("#newProject .primary")
        wait(
            "document.querySelector('#openError').textContent.includes('already exists')"
        )
        page.click("#cancel")
        second, b = create("Second")
        assert b["project_changed"] and b["revision"] != a["revision"]
        assert tool("open", mode="active")["revision"] == b["revision"]
        assert "error" in tool("open", path=str(first))
        page.click("#open")
        page.fill("#path", str(first / "Demo.kicad_pro"))
        page.click("#loadpath button")
        wait("document.title.includes('Demo')")
        assert tool("inspect", query="summary")["project_changed"]
        pcb = first / "Demo.kicad_pcb"
        original = pcb.read_bytes()
        draft = tool(
            "draft",
            revision=a["revision"],
            board=dict(width_nm=60000000, height_nm=40000000),
        )
        assert draft.get("validation", {}).get("allowed"), draft
        tx = dict(transaction=draft["transaction"], digest=draft["digest"])
        assert "error" in tool(
            "transaction", **(tx | dict(digest="wrong")), action="commit"
        )
        out = tool("transaction", **tx, action="commit")
        assert out.get("in_place") and pcb.read_bytes() != original, out
        wait("rev=>model.revision===rev", arg=draft["digest"])
        assert (first / ".circuitforge/agent-feed.jsonl").exists()
        assert not list(first.parent.glob("*.cf-export-*"))
        assert tool("transaction", **tx, action="commit")["replayed"]
        assert tool("transaction", **tx, action="undo")["restored_checkpoint"]
        wait("rev=>model.revision===rev", arg=a["revision"])
        assert pcb.read_bytes() == original and template() == before
        # Exercise a titled schematic through layout, auto-sizing and refill.
        data = tool("inspect", query="library", full=True)
        cap = next(c for c in data["symbols"] if c["lib"] == "CircuitForge:Capacitor")
        parts, wires = [], [[], []]
        for i in range(2):
            xy = [101600000, 63500000 + 25400000 * i]
            parts.append(
                dict(
                    id=None,
                    reference=f"C{i + 1}",
                    lib=cap["lib"],
                    value="100n",
                    angle=0,
                    xy=xy,
                )
            )
            for wire, pin in zip(wires, cap["pins_by_angle"]["0"]):
                wire.append([x + d for x, d in zip(xy, pin["offset_nm"])])

        def commit(d):
            assert d.get("validation", {}).get("allowed"), d
            out = tool(
                "transaction",
                transaction=d["transaction"],
                digest=d["digest"],
                action="commit",
            )
            assert out.get("in_place"), out
            wait("rev=>model.revision===rev", arg=d["digest"])
            return d["digest"]

        rev = commit(
            tool(
                "draft",
                revision=a["revision"],
                sheets=[dict(file="Demo.kicad_sch", symbols=parts, wires=wires)],
            )
        )
        poses = [
            dict(
                reference=f"C{i + 1}",
                rotation=0,
                x_nm=(85 + 20 * i) * 1000000,
                y_nm=(75 + 20 * i) * 1000000,
            )
            for i in range(2)
        ]
        layout = tool("layout", revision=rev, placements=poses)
        assert "digest" in layout, layout
        net = layout["pads"]["footprints"][0]["pads"][0]["net"]
        pins = [fp["pads"][1] for fp in layout["pads"]["footprints"]]
        track = dict(
            net=pins[0]["net"],
            layer="F.Cu",
            width_nm=300000,
            points=[p["xy_nm"] for p in pins],
        )
        placed = tool(
            "draft",
            revision=rev,
            routes=[track],
            layout=layout["digest"],
            placements=poses,
            zones=[dict(net=net, layer="F.Cu", clearance_nm=300000)],
        )
        commit(placed)
        assert placed["validation"]["geometry"]["outline_area_ratio"] < 2
        assert placed["validation"]["zones"]["zones"][0]["fill"]["polygons"] > 0
        assert len(page.evaluate("model.footprints")) == 2
        assert "(version 20260206)" in pcb.read_text()
        assert "(version 20260306)" in pcb.with_suffix(".kicad_sch").read_text()
        assert "(net 1 " not in pcb.read_text() and '(net "' in pcb.read_text()
        assert {
            p["net"]
            for f in tool("inspect", query="board")["footprints"]
            for p in f["pads"]
        } == {net, track["net"]}
        # The review keeps the loads beside the project without changing it.
        checked = tool("inspect", query="review", currents_a={net: 0.1})
        assert checked["revision"] == placed["digest"], checked
        assert checked["loads"]["nets"][0]["net"] == net
        assert list((first / ".circuitforge").glob("review-*.json"))
        assert tool("inspect", query="summary")["revision"] == placed["digest"]
        fab = tool("manufacture", revision=placed["digest"])
        assert "final_review" not in fab
        assert "output" in fab, fab
        page.click("#mcp")
        assert json.loads(page.input_value("#mcpJson"))["mcpServers"]["circuitforge"][
            "args"
        ] == ["mcp"]
        for client, path in [
            ("antigravity", ".gemini/config/mcp_config.json"),
            ("claude", "appdata/Claude/claude_desktop_config.json"),
        ]:
            file = root / path
            file.parent.mkdir(parents=True, exist_ok=True)
            file.write_text('{"mcpServers":{"other":{}}}')
            page.click("#mcpClose")
            page.click("#mcp")
            box = f'#agentList input[value="{client}"]'
            page.wait_for_selector(box)
            for other in page.locator("#agentList input:checked:enabled").all():
                other.uncheck()
            page.check(box)
            page.click("#connectAgents")
            wait(
                "()=>document.querySelector('#connectionStatus').textContent.startsWith('Connected')"
            )
            assert set(json.loads(file.read_text())["mcpServers"]) == {
                "other",
                "circuitforge",
            }
        browser.close()
    server.kill()
    server.wait()
    closed()
    print(
        "PASS live workspace, MCP switch, transaction, refresh, undo, client configuration"
    )
finally:
    server.kill()
    mcp.kill()
